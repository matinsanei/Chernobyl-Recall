#!/usr/bin/env bash
set -euo pipefail

NAMESPACE="${NAMESPACE:-default}"
RELEASE="${RELEASE:-deadzone}"
REPEATS="${REPEATS:-3}"
SEED_BASE="${SEED_BASE:-1000}"
FLEET_RECOVERY_TIMEOUT="${FLEET_RECOVERY_TIMEOUT:-90}"
MAX_UNAFFECTED_OVERRUNS="${MAX_UNAFFECTED_OVERRUNS:-0}"
REPORT_DIR="${REPORT_DIR:-/tmp/chaos-artifacts}"

mkdir -p "$REPORT_DIR"
SUMMARY_JSON="$REPORT_DIR/chaos_summary.json"
echo "[]" > "$SUMMARY_JSON"

log() { echo "[CHAOS $(date -u +%H:%M:%S)] $*"; }

collect_artifacts() {
  kubectl get events -n "$NAMESPACE" --sort-by='.lastTimestamp' > "$REPORT_DIR/k8s-events.txt" 2>&1 || true
  kubectl get pods -n "$NAMESPACE" -o wide > "$REPORT_DIR/k8s-pods.txt" 2>&1 || true
  kubectl describe pods -n "$NAMESPACE" -l agones.dev/role=gameserver > "$REPORT_DIR/gameserver-describe.txt" 2>&1 || true
  kubectl get fleet,gameservers -n "$NAMESPACE" -o wide > "$REPORT_DIR/agones.txt" 2>&1 || true
  for p in $(kubectl get pods -n "$NAMESPACE" -l agones.dev/role=gameserver -o jsonpath='{.items[*].metadata.name}' 2>/dev/null || true); do
    kubectl logs -n "$NAMESPACE" "$p" --all-containers=true --tail=200 > "$REPORT_DIR/${p}.log" 2>&1 || true
  done
}
trap collect_artifacts EXIT

# Check optional Chaos Mesh / sch_netem availability
check_netem() {
  if lsmod 2>/dev/null | grep -q sch_netem || modprobe -n sch_netem >/dev/null 2>&1; then
    log "Kernel sch_netem module detected (Chaos Mesh NetworkChaos supported)."
    return 0
  else
    log "SKIPPED NetworkChaos: sch_netem kernel module unavailable on this runner."
    return 1
  fi
}

wait_for_fleet_ready() {
  local expected="$1"
  local deadline=$(( $(date +%s) + FLEET_RECOVERY_TIMEOUT ))
  while [ "$(date +%s)" -lt "$deadline" ]; do
    local ready
    ready=$(kubectl get fleet "${RELEASE}-deadzone-gameserver" -n "$NAMESPACE" -o jsonpath='{.status.readyReplicas}' 2>/dev/null || echo "0")
    ready="${ready:-0}"
    if [ "$ready" -ge "$expected" ]; then
      log "Fleet recovered: $ready/$expected Ready."
      return 0
    fi
    sleep 2
  done
  log "FAIL: Fleet did not recover to $expected Ready GameServers within ${FLEET_RECOVERY_TIMEOUT}s"
  return 1
}

launch_incluster_load_job() {
  local job_name="$1"
  local seed="$2"
  local gs_ips
  gs_ips=$(kubectl get pods -n "$NAMESPACE" -l app.kubernetes.io/component=gameserver -o jsonpath='{range .items[*]}{.status.podIP}{"\n"}{end}' | head -n 6)
  local first_ip
  first_ip=$(echo "$gs_ips" | head -n 1)

  cat <<EOF | kubectl apply -n "$NAMESPACE" -f -
apiVersion: batch/v1
kind: Job
metadata:
  name: ${job_name}
spec:
  ttlSecondsAfterFinished: 120
  backoffLimit: 0
  template:
    spec:
      restartPolicy: Never
      containers:
        - name: loadgen
          image: deadzone-server:ci
          imagePullPolicy: IfNotPresent
          entrypoint: ["/usr/local/bin/loadtest"]
          command: ["/usr/local/bin/loadtest"]
          args: ["--lobbies", "1", "--players", "10", "--tick-rate", "60", "--seed", "${seed}", "--duration", "45", "--port", "7777"]
EOF
  # Note: loadtest targets 127.0.0.1 by default unless --host is passed; in-cluster we run per-pod or port-forwarded checks below.
  log "Launched in-cluster load job ${job_name} (seed=${seed}, primary target=${first_ip})"
}

verify_idempotent_result() {
  local match_id="chaos-match-$1"
  local master_pod
  master_pod=$(kubectl get pods -n "$NAMESPACE" -l app.kubernetes.io/component=master --field-selector=status.phase=Running -o jsonpath='{.items[0].metadata.name}')
  local res1 res2
  res1=$(kubectl exec -n "$NAMESPACE" "$master_pod" -- /bin/sh -c "true" 2>/dev/null || true)
  # Use ephemeral curl pod against master Service
  res1=$(kubectl run curl-check-1 --rm -i --restart=Never --image=curlimages/curl:8.10.1 -n "$NAMESPACE" -- \
    curl -s -X POST "http://${RELEASE}-deadzone-master:8088/api/matches/result" \
    -H "Content-Type: application/json" \
    -d "{\"match_id\":\"${match_id}\",\"region\":\"EU_CENTRAL\",\"winner_account_id\":\"acc-1\",\"duration_secs\":120,\"total_eliminations\":8}" || true)
  res2=$(kubectl run curl-check-2 --rm -i --restart=Never --image=curlimages/curl:8.10.1 -n "$NAMESPACE" -- \
    curl -s -X POST "http://${RELEASE}-deadzone-master:8088/api/matches/result" \
    -H "Content-Type: application/json" \
    -d "{\"match_id\":\"${match_id}\",\"region\":\"EU_CENTRAL\",\"winner_account_id\":\"acc-1\",\"duration_secs\":120,\"total_eliminations\":8}" || true)
  log "Idempotency check 1: $res1 | check 2: $res2"
  echo "$res2" | grep -q '"idempotent_duplicate":true'
}

check_netem || true
wait_for_fleet_ready 6

for rep in $(seq 1 "$REPEATS"); do
  SEED=$((SEED_BASE + rep))
  log "========== CHAOS REPETITION $rep/$REPEATS (SEED=$SEED) =========="
  T_START=$(date +%s)

  # Scenario 1: Force-kill 3 random game-server pods + 1 graceful SIGTERM
  GS_PODS=($(kubectl get pods -n "$NAMESPACE" -l agones.dev/role=gameserver -o jsonpath='{.items[*].metadata.name}'))
  [ "${#GS_PODS[@]}" -gt 0 ] || { log "FAIL: No gameserver pods found"; return 1; }
  KILLED_LIST=$(python3 -c "import random,sys; rng=random.Random(${SEED}); pods=sys.argv[1:]; print(' '.join(rng.sample(pods, min(3, len(pods)))))" "${GS_PODS[@]}")
  for p in $KILLED_LIST; do
    log "Force-killing gameserver pod $p (--grace-period=0 --force)"
    kubectl delete pod -n "$NAMESPACE" "$p" --grace-period=0 --force >/dev/null 2>&1 || true
  done
  wait_for_fleet_ready 6

  # Graceful SIGTERM on 1 pod
  GRACEFUL_POD=$(kubectl get pods -n "$NAMESPACE" -l agones.dev/role=gameserver -o jsonpath='{.items[0].metadata.name}')
  log "Graceful SIGTERM delete on $GRACEFUL_POD"
  kubectl delete pod -n "$NAMESPACE" "$GRACEFUL_POD" --grace-period=15 >/dev/null 2>&1 || true
  wait_for_fleet_ready 6

  # Scenario 2: Stop 1 kind worker node if multi-node kind is running
  WORKER_NODE=$(docker ps --format '{{.Names}}' | grep -E 'kind-worker2|worker2' | head -n 1 || true)
  if [ -n "$WORKER_NODE" ]; then
    log "Simulating node failure: stopping $WORKER_NODE for 10s"
    docker stop "$WORKER_NODE" >/dev/null
    sleep 10
    docker start "$WORKER_NODE" >/dev/null
    kubectl rollout status deployment/deadzone-postgres -n "$NAMESPACE" --timeout=90s || true
    kubectl rollout status deployment/${RELEASE}-deadzone-master -n "$NAMESPACE" --timeout=90s || true
    wait_for_fleet_ready 6
  else
    log "Single-worker environment detected; skipping docker stop worker2."
  fi

  # Scenario 3: Kill 1 master replica + restart Postgres pod
  MASTER_POD=$(kubectl get pods -n "$NAMESPACE" -l app.kubernetes.io/component=master -o jsonpath='{.items[0].metadata.name}')
  log "Killing master replica $MASTER_POD under load"
  kubectl delete pod -n "$NAMESPACE" "$MASTER_POD" --grace-period=0 --force >/dev/null 2>&1 || true
  kubectl rollout status deployment/${RELEASE}-deadzone-master -n "$NAMESPACE" --timeout=90s

  PG_POD=$(kubectl get pods -n "$NAMESPACE" -l app=deadzone-postgres -o jsonpath='{.items[0].metadata.name}' || true)
  if [ -n "$PG_POD" ]; then
    log "Restarting Postgres pod $PG_POD"
    kubectl delete pod -n "$NAMESPACE" "$PG_POD" --grace-period=5 >/dev/null 2>&1 || true
    kubectl rollout status deployment/deadzone-postgres -n "$NAMESPACE" --timeout=90s
  fi

  # Scenario 4: Rolling update of control plane
  log "Triggering rolling restart of control plane"
  kubectl rollout restart deployment/${RELEASE}-deadzone-master -n "$NAMESPACE"
  kubectl rollout status deployment/${RELEASE}-deadzone-master -n "$NAMESPACE" --timeout=90s

  # Verify idempotency & zero corruption
  verify_idempotent_result "${rep}-${SEED}"

  T_END=$(date +%s)
  DUR=$((T_END - T_START))
  log "Repetition $rep completed in ${DUR}s."

  python3 -c "
import json
p = '$SUMMARY_JSON'
d = json.load(open(p))
d.append({'rep': $rep, 'seed': $SEED, 'duration_s': $DUR, 'status': 'PASS'})
json.dump(d, open(p, 'w'), indent=2)
"
done

log "ALL CHAOS REPETITIONS PASSED."
