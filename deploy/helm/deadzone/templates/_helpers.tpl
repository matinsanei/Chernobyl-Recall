{{- define "deadzone.name" -}}
{{- .Chart.Name | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{- define "deadzone.fullname" -}}
{{- printf "%s-%s" .Release.Name (include "deadzone.name" .) | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{- define "deadzone.labels" -}}
app.kubernetes.io/name: {{ include "deadzone.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
{{- end -}}
