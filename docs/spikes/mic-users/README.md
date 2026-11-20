# Spike: Welche App benutzt gerade das Mikrofon?

Kleines Rust-Programm ohne Abhängigkeiten. Es fragt Core Audio (macOS 14+) jede Sekunde nach den Prozessen, die gerade aufnehmen (`kAudioHardwarePropertyProcessObjectList`, `kAudioProcessPropertyIsRunningInput`, `…PID`, `…BundleID`, `…IsRunningOutput`). Dafür braucht es **keine Berechtigung**. Grundlage für die geplante Meeting-Erkennung.

```bash
cargo build --release
./target/release/mic-users 300   # Sekunden
```

## Ergebnis (2026-11-20, macOS 26.6.2, Intel)

```
[  34 s] microphone in use: com.pais.handy (pid 20103)
[  56 s] microphone in use: com.pais.handy (pid 20103)
[  56 s] microphone in use: com.microsoft.teams2.modulehost (pid 20243), also playing audio
[  73 s] microphone in use: com.pais.handy (pid 20103)
[  88 s] no app is using a microphone
```

- **Teams** nimmt nicht über die Haupt-App auf, sondern über den Hilfsprozess `com.microsoft.teams2.modulehost`. Beginn und Ende des Anrufs kamen sekundengenau an.
- Ein Anruf **nimmt auf und spielt gleichzeitig ab** („also playing audio“), Handys Diktat nur auf. Das taugt als allgemeines Zeichen für unbekannte Apps.
- **Handy** selbst heißt `com.pais.handy` und muss ausgenommen werden.
- Nicht getestet: Zoom, Google Meet im Browser, FaceTime, Webex, Slack.
