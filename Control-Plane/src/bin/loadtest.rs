use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;

const PKT_HANDSHAKE: u8 = 0x01;
const PKT_TRANSFORM: u8 = 0x02;
const PKT_WEAPON_FIRE: u8 = 0x03;
const PKT_DAMAGE_EVENT: u8 = 0x04;
const PKT_HANDSHAKE_COMPLETE: u8 = 0x06;
const PKT_CHALLENGE: u8 = 0x80;
const PKT_HANDSHAKE_ACK: u8 = 0x81;
const PKT_STATE_SNAPSHOT: u8 = 0x82;
const PKT_MATCH_ABORTED: u8 = 0x86;

fn read_proc_cpu_ticks(pid: u32) -> Option<(u64, u64, u64)> {
    let stat = std::fs::read_to_string(format!("/proc/{}/stat", pid)).ok()?;
    let rparen = stat.rfind(')')?;
    let rest: Vec<&str> = stat[rparen + 2..].split_whitespace().collect();
    // After ')': index 0 is state (field 3). utime is field 14 (idx 11), stime is field 15 (idx 12), rss is field 24 (idx 21)
    let utime: u64 = rest.get(11)?.parse().ok()?;
    let stime: u64 = rest.get(12)?.parse().ok()?;
    let rss_pages: u64 = rest.get(21)?.parse().ok()?;
    Some((utime, stime, rss_pages))
}

fn read_avg_cpu_mhz() -> f64 {
    if let Ok(info) = std::fs::read_to_string("/proc/cpuinfo") {
        let freqs: Vec<f64> = info
            .lines()
            .filter(|l| l.starts_with("cpu MHz"))
            .filter_map(|l| l.split(':').nth(1)?.trim().parse::<f64>().ok())
            .collect();
        if !freqs.is_empty() {
            return freqs.iter().sum::<f64>() / freqs.len() as f64;
        }
    }
    2500.0
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut players_per_lobby: u32 = 300;
    let mut num_lobbies: u32 = 1;
    let mut duration_secs: u64 = 600;
    let mut tick_rate_hz: u32 = 60;
    let mut seed: u64 = 42;
    let mut hostile: bool = false;
    let mut server_pid: u32 = 0;
    let mut base_port: u16 = 7777;
    let mut target_host: String = "127.0.0.1".to_string();

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--players" if i + 1 < args.len() => {
                players_per_lobby = args[i + 1].parse().unwrap_or(300);
                i += 2;
            }
            "--lobbies" if i + 1 < args.len() => {
                num_lobbies = args[i + 1].parse().unwrap_or(1).max(1);
                i += 2;
            }
            "--duration" if i + 1 < args.len() => {
                duration_secs = args[i + 1].parse().unwrap_or(600);
                i += 2;
            }
            "--tick-rate" if i + 1 < args.len() => {
                tick_rate_hz = args[i + 1].parse().unwrap_or(60).clamp(10, 120);
                i += 2;
            }
            "--seed" if i + 1 < args.len() => {
                seed = args[i + 1].parse().unwrap_or(42);
                i += 2;
            }
            "--hostile" => {
                hostile = true;
                i += 1;
            }
            "--pid" if i + 1 < args.len() => {
                server_pid = args[i + 1].parse().unwrap_or(0);
                i += 2;
            }
            "--port" if i + 1 < args.len() => {
                base_port = args[i + 1].parse().unwrap_or(7777);
                i += 2;
            }
            "--host" if i + 1 < args.len() => {
                target_host = args[i + 1].clone();
                i += 2;
            }
            _ => i += 1,
        }
    }

    let tick_us = 1_000_000 / tick_rate_hz as u64;
    let total_players = players_per_lobby * num_lobbies;
    println!(
        "=== Dead Zone Multi-Lobby Stress Test ===\nLobbies: {} x {} players = {} total | Tick: {} Hz ({}us) | Seed: {} | Hostile: {} | Duration: {}s | Server PID: {}",
        num_lobbies, players_per_lobby, total_players, tick_rate_hz, tick_us, seed, hostile, duration_secs, server_pid
    );

    let rtt_samples = Arc::new(Mutex::new(Vec::<u64>::with_capacity(200_000)));
    let snapshots_rx = Arc::new(AtomicU64::new(0));
    let damages_rx = Arc::new(AtomicU64::new(0));
    let packets_tx = Arc::new(AtomicU64::new(0));
    let shots_tx = Arc::new(AtomicU64::new(0));

    let test_start = Instant::now();
    let test_duration = Duration::from_secs(duration_secs);

    // Spawn N_lobbies * players_per_lobby concurrent player tasks
    let mut handles = Vec::with_capacity(total_players as usize);
    for lobby_idx in 0..num_lobbies {
        let lobby_id = lobby_idx + 1;
        let server_addr: SocketAddr = format!("{}:{}", target_host, base_port + lobby_idx as u16)
            .parse()
            .unwrap();
        for p_idx in 1..=players_per_lobby {
            let pid = p_idx;
            let global_idx = lobby_idx * players_per_lobby + p_idx;
            let rtt_ref = rtt_samples.clone();
            let snap_ref = snapshots_rx.clone();
            let dmg_ref = damages_rx.clone();
            let pkt_ref = packets_tx.clone();
            let shot_ref = shots_tx.clone();

            handles.push(tokio::spawn(async move {
                let sock = match UdpSocket::bind("127.0.0.1:0").await {
                    Ok(s) => s,
                    Err(_) => return,
                };
                if sock.connect(server_addr).await.is_err() {
                    return;
                }

                // Stagger join across ~2s
                tokio::time::sleep(Duration::from_micros((global_idx as u64) * 250)).await;

                // 1. Handshake
                let mut hs = [0u8; 9];
                hs[0] = PKT_HANDSHAKE;
                hs[1..5].copy_from_slice(&pid.to_le_bytes());
                hs[5..9].copy_from_slice(&lobby_id.to_le_bytes());
                let _ = sock.send(&hs).await;
                pkt_ref.fetch_add(1, Ordering::Relaxed);

                let angle = (pid as f32) * 2.3999632;
                let base_r = ((pid % 300) as f32).sqrt() * 25.0;
                let mut x = base_r * angle.cos();
                let mut y = base_r * angle.sin();
                let z = 10.0_f32;
                let mut yaw = angle;

                let mut seq: u32 = 1;
                let mut rng_state: u64 = seed ^ ((global_idx as u64).wrapping_mul(0x9E3779B97F4A7C15));
                let mut tick_interval = tokio::time::interval(Duration::from_micros(tick_us));
                tick_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

                let mut recv_buf = [0u8; 2048];
                let mut local_rtts: Vec<u64> = Vec::with_capacity(256);

                loop {
                    if test_start.elapsed() >= test_duration {
                        break;
                    }

                    tokio::select! {
                        _ = tick_interval.tick() => {
                            rng_state = rng_state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                            let turn = (((rng_state >> 33) as f32) / (u32::MAX as f32) - 0.5) * 0.08;
                            yaw += 0.02 + turn;
                            let vx = yaw.cos() * 4.5;
                            let vy = yaw.sin() * 4.5;
                            x += vx * 0.0333;
                            y += vy * 0.0333;

                            let ts = test_start.elapsed().as_micros() as u64;
                            let mut pkt = [0u8; 50];
                            pkt[0] = PKT_TRANSFORM;
                            pkt[1..5].copy_from_slice(&pid.to_le_bytes());
                            pkt[5..9].copy_from_slice(&seq.to_le_bytes());
                            pkt[9..17].copy_from_slice(&ts.to_le_bytes());
                            pkt[17..21].copy_from_slice(&x.to_le_bytes());
                            pkt[21..25].copy_from_slice(&y.to_le_bytes());
                            pkt[25..29].copy_from_slice(&z.to_le_bytes());
                            pkt[29..33].copy_from_slice(&yaw.to_le_bytes());
                            pkt[33..37].copy_from_slice(&0.0f32.to_le_bytes());
                            pkt[37..41].copy_from_slice(&vx.to_le_bytes());
                            pkt[41..45].copy_from_slice(&vy.to_le_bytes());
                            pkt[45..49].copy_from_slice(&0.0f32.to_le_bytes());
                            pkt[49] = 1;
                            let _ = sock.send(&pkt).await;
                            pkt_ref.fetch_add(1, Ordering::Relaxed);

                            if (seq + pid).is_multiple_of(8) {
                                let mut fire = [0u8; 43];
                                fire[0] = PKT_WEAPON_FIRE;
                                fire[1..5].copy_from_slice(&pid.to_le_bytes());
                                fire[5..9].copy_from_slice(&seq.to_le_bytes());
                                fire[9..17].copy_from_slice(&ts.to_le_bytes());
                                fire[17..19].copy_from_slice(&1u16.to_le_bytes());
                                fire[19..23].copy_from_slice(&x.to_le_bytes());
                                fire[23..27].copy_from_slice(&y.to_le_bytes());
                                fire[27..31].copy_from_slice(&z.to_le_bytes());
                                fire[31..35].copy_from_slice(&yaw.cos().to_le_bytes());
                                fire[35..39].copy_from_slice(&yaw.sin().to_le_bytes());
                                fire[39..43].copy_from_slice(&0.0f32.to_le_bytes());
                                let _ = sock.send(&fire).await;
                                pkt_ref.fetch_add(1, Ordering::Relaxed);
                                shot_ref.fetch_add(1, Ordering::Relaxed);
                            }
                            seq = seq.wrapping_add(1);
                        }
                        res = sock.recv(&mut recv_buf) => {
                            if let Ok(len) = res {
                                if len > 0 {
                                    match recv_buf[0] {
                                        PKT_STATE_SNAPSHOT if len >= 19 => {
                                            snap_ref.fetch_add(1, Ordering::Relaxed);
                                            let echoed_ts = u64::from_le_bytes(recv_buf[5..13].try_into().unwrap());
                                            if echoed_ts > 0 && seq.is_multiple_of(5) {
                                                let now = test_start.elapsed().as_micros() as u64;
                                                if now >= echoed_ts {
                                                    local_rtts.push(now - echoed_ts);
                                                    if local_rtts.len() >= 128 {
                                                        let mut g = rtt_ref.lock().unwrap();
                                                        if g.len() < 400_000 {
                                                            g.extend_from_slice(&local_rtts);
                                                        }
                                                        local_rtts.clear();
                                                    }
                                                }
                                            }
                                        }
                                        PKT_CHALLENGE if len >= 27 => {
                                            let mut complete = [0u8; 29];
                                            complete[0] = PKT_HANDSHAKE_COMPLETE;
                                            complete[1..3].copy_from_slice(&1u16.to_le_bytes());
                                            complete[3..7].copy_from_slice(&pid.to_le_bytes());
                                            complete[7..11].copy_from_slice(&lobby_id.to_le_bytes());
                                            complete[11..27].copy_from_slice(&recv_buf[3..19]);
                                            complete[27..29].copy_from_slice(&0u16.to_le_bytes());
                                            let _ = sock.send(&complete).await;
                                            pkt_ref.fetch_add(1, Ordering::Relaxed);
                                        }
                                        PKT_DAMAGE_EVENT => {
                                            dmg_ref.fetch_add(1, Ordering::Relaxed);
                                        }
                                        PKT_MATCH_ABORTED => break,
                                        PKT_HANDSHAKE_ACK => {}
                                        _ => {}
                                    }
                                }
                            }
                        }
                    }
                }
                if !local_rtts.is_empty() {
                    let mut g = rtt_ref.lock().unwrap();
                    if g.len() < 400_000 {
                        g.extend_from_slice(&local_rtts);
                    }
                }
            }));
        }
    }

    if hostile {
        let target_addr: SocketAddr = format!("127.0.0.1:{}", base_port).parse().unwrap();
        handles.push(tokio::spawn(async move {
            let sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let _ = sock.connect(target_addr).await;
            let mut interval = tokio::time::interval(Duration::from_micros(200)); // ~5,000 pkt/s flood
            let mut n: u32 = 0;
            loop {
                if test_start.elapsed() >= test_duration {
                    break;
                }
                interval.tick().await;
                n = n.wrapping_add(1);
                match n % 4 {
                    0 => {
                        // Oversized garbage packet (1400 bytes)
                        let garbage = [0xFFu8; 1400];
                        let _ = sock.send(&garbage).await;
                    }
                    1 => {
                        // NaN transform injection
                        let mut bad = [0u8; 50];
                        bad[0] = PKT_TRANSFORM;
                        bad[1..5].copy_from_slice(&1u32.to_le_bytes());
                        bad[17..21].copy_from_slice(&f32::NAN.to_le_bytes());
                        let _ = sock.send(&bad).await;
                    }
                    2 => {
                        // Truncated packet
                        let _ = sock.send(&[PKT_WEAPON_FIRE, 0x01, 0x02]).await;
                    }
                    _ => {
                        // Spoofed handshake flood
                        let mut hs = [0u8; 9];
                        hs[0] = PKT_HANDSHAKE;
                        hs[1..5].copy_from_slice(&(999000 + (n % 500)).to_le_bytes());
                        hs[5..9].copy_from_slice(&1u32.to_le_bytes());
                        let _ = sock.send(&hs).await;
                    }
                }
            }
        }));
    }

    // Monitor CPU & print periodic reports every 30s
    let cpu_start = if server_pid > 0 {
        read_proc_cpu_ticks(server_pid)
    } else {
        None
    };
    let mut prev_cpu = cpu_start;
    let mut prev_wall = Instant::now();
    let mut mhz_samples: Vec<f64> = Vec::new();

    while test_start.elapsed() < test_duration {
        let sleep_for =
            Duration::from_secs(30).min(test_duration.saturating_sub(test_start.elapsed()));
        if sleep_for.is_zero() {
            break;
        }
        tokio::time::sleep(sleep_for).await;

        let elapsed = test_start.elapsed().as_secs_f64();
        let avg_mhz = read_avg_cpu_mhz();
        mhz_samples.push(avg_mhz);

        if server_pid > 0 {
            if let (Some((u0, s0, _)), Some((u1, s1, rss))) =
                (prev_cpu, read_proc_cpu_ticks(server_pid))
            {
                let dt_wall = prev_wall.elapsed().as_secs_f64();
                let dt_cpu_secs = ((u1 - u0) + (s1 - s0)) as f64 / 100.0; // CLK_TCK = 100 Hz on Linux
                let cpu_cores = dt_cpu_secs / dt_wall;
                let rss_mb = (rss * 4096) as f64 / (1024.0 * 1024.0);
                println!(
                    "[{:5.1}s] Server CPU: {:.4} CPU-sec/sec (cores) | User: {:.2}s Sys: {:.2}s | RSS: {:.1} MB | Avg Clock: {:.0} MHz | Snaps RX: {} | Shots TX: {} | Hits: {}",
                    elapsed,
                    cpu_cores,
                    (u1 - u0) as f64 / 100.0,
                    (s1 - s0) as f64 / 100.0,
                    rss_mb,
                    avg_mhz,
                    snapshots_rx.load(Ordering::Relaxed),
                    shots_tx.load(Ordering::Relaxed),
                    damages_rx.load(Ordering::Relaxed),
                );
                prev_cpu = Some((u1, s1, rss));
                prev_wall = Instant::now();
            }
        }
    }

    for h in handles {
        let _ = h.await;
    }

    let total_wall = test_start.elapsed().as_secs_f64();
    println!("\n=== FINAL 10-MINUTE STRESS TEST REPORT ===");
    println!("Wall Duration: {:.2}s", total_wall);
    println!(
        "Total Packets Sent: {} ({:.1} pkt/s)",
        packets_tx.load(Ordering::Relaxed),
        packets_tx.load(Ordering::Relaxed) as f64 / total_wall
    );
    println!(
        "Total Shots Fired: {} ({:.1} shots/s)",
        shots_tx.load(Ordering::Relaxed),
        shots_tx.load(Ordering::Relaxed) as f64 / total_wall
    );
    println!(
        "Total Snapshots Recv: {} ({:.1} snap/s)",
        snapshots_rx.load(Ordering::Relaxed),
        snapshots_rx.load(Ordering::Relaxed) as f64 / total_wall
    );
    println!(
        "Total Damage Events Recv: {}",
        damages_rx.load(Ordering::Relaxed)
    );

    if server_pid > 0 {
        if let (Some((u0, s0, _)), Some((u1, s1, rss))) =
            (cpu_start, read_proc_cpu_ticks(server_pid))
        {
            let total_user = (u1 - u0) as f64 / 100.0;
            let total_sys = (s1 - s0) as f64 / 100.0;
            let total_cpu = total_user + total_sys;
            let avg_cores = total_cpu / total_wall;
            let avg_mhz = if mhz_samples.is_empty() {
                read_avg_cpu_mhz()
            } else {
                mhz_samples.iter().sum::<f64>() / mhz_samples.len() as f64
            };
            let ghz_secs_per_sec = avg_cores * (avg_mhz / 1000.0);
            let rss_mb = (rss * 4096) as f64 / (1024.0 * 1024.0);
            println!(
                "Server Total CPU Time: {:.2} CPU-seconds (User: {:.2}s, Kernel/Sys: {:.2}s)",
                total_cpu, total_user, total_sys
            );
            println!(
                "Server Avg CPU Consumption: {:.4} CPU-cores (={:.2} CPU-ms/sec) | {:.4} GHz-sec/sec @ {:.0} MHz avg clock | RSS: {:.1} MB",
                avg_cores, avg_cores * 1000.0, ghz_secs_per_sec, avg_mhz, rss_mb
            );
        }
    }

    let mut rtts = rtt_samples.lock().unwrap();
    if !rtts.is_empty() {
        rtts.sort_unstable();
        let n = rtts.len();
        let avg = rtts.iter().sum::<u64>() as f64 / n as f64;
        let p50 = rtts[n / 2];
        let p95 = rtts[(n * 95) / 100];
        let p99 = rtts[(n * 99) / 100];
        let max = rtts[n - 1];
        println!(
            "Per-Player End-to-End Input-to-Snapshot Delay (n={}):\n  avg: {:.2} ms | p50: {:.2} ms | p95: {:.2} ms | p99: {:.2} ms | max: {:.2} ms",
            n,
            avg / 1000.0,
            p50 as f64 / 1000.0,
            p95 as f64 / 1000.0,
            p99 as f64 / 1000.0,
            max as f64 / 1000.0,
        );
    }
}
