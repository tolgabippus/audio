Read @AGENTS.md

# Fork-Notizen (tolgabippus/audio)

Dieser Abschnitt hält fest, was in einer früheren Claude-Code-Sitzung (Cloud, 2026-11-04) besprochen und geprüft wurde. Er ergänzt `AGENTS.md`, die Projektregeln dort gelten weiter.

## Ausgangslage

- Dieses Repo ist ein Fork von [cjpais/Handy](https://github.com/cjpais/Handy), Stand **v0.10.0**. Am 2026-11-04 war `HEAD` (`82dfab9`) vollständig in `cjpais/Handy@main` enthalten, es gab keine eigenen Änderungen.
- Upstream nachziehen:
  ```bash
  git remote add upstream https://github.com/cjpais/Handy.git   # einmalig
  git fetch upstream && git merge upstream/main
  ```
- Upstream ist im Feature-Freeze (siehe `AGENTS.md`). Eigene Features wie die Meeting-Aufnahme sind deshalb nur für diesen Fork gedacht, nicht als PR für Upstream.

## Rechner des Besitzers

- **MacBook Pro 2019, Intel i9-9980HK, 64 GB RAM, macOS 26.6.2** (geprüft am 2026-11-04).
- Toolchain (2026-11-04 eingerichtet): Xcode (Swift 6.2, SDK 26.2), Rust 1.99 per rustup, Bun 1.4 per bun.sh-Installer, cmake 4.3, Homebrew. In Befehlen aus Claude Code ggf. `export PATH="$HOME/.cargo/bin:$HOME/.bun/bin:$PATH"` voranstellen.
- `CMAKE_POLICY_VERSION_MINIMUM=3.5 bun run tauri dev` läuft. Der erste Build dauerte gut 6 Minuten. transcribe-cpp meldet nur ein Compute-Device: CPU.
- Handy 0.10.0 ist über Homebrew installiert (`brew install --cask handy`), also die offizielle, signierte Upstream-Version unter `/Applications/Handy.app`.
- Homebrew unterstützt Intel-Macs nur noch als „Tier 3“ (keine Bottles mehr). Casks installieren trotzdem normal. Ein alter Tap `adntgv/tap` wird als „nicht vertrauenswürdig“ gemeldet und hat nichts mit Handy zu tun.
- Standard-Shortcuts auf macOS (`src-tauri/src/settings.rs`): `option+space` diktieren, `option+shift+space` diktieren mit LLM-Nachbearbeitung, `escape` abbrechen.

### Modellempfehlung für diesen Rechner

Ohne Apple Silicon sind Modelle, die auf der CPU schnell sind, die beste Wahl. Die Grafikkarte im Intel-Mac hilft vermutlich wenig. Die Empfehlung stützt sich nur auf `src-tauri/src/catalog/catalog.json` und ist **auf dem Gerät nicht gemessen**.

1. **Parakeet Ultra** (627M): laut Katalog die beste Genauigkeit für 25 europäische Sprachen inkl. Deutsch
2. **Parakeet TDT 0.6B v3** (627M): bewährter Standard, schnell, erkennt die Sprache automatisch
3. **Canary 1B v2** (980M): Alternative für europäische Sprachen

- Eher meiden: Whisper Large v3 / Turbo, Qwen3-ASR 1.7B, Voxtral, Granite 2B, Cohere Transcribe. Sie sind laut Katalog „Best on Apple Silicon or a GPU“ bzw. „Slow without a GPU“.
- Unter Einstellungen → Erweitert → Acceleration CPU und GPU vergleichen. Sprache fest auf Deutsch stellen, wenn fast nur Deutsch gesprochen wird.

## Sicherheits-Check (2026-11-04)

Der Code wurde stichprobenartig geprüft. Das war kein vollständiges Audit. **Es gab keine Hinweise auf bösartigen Code.**

- **Netzwerk:** Netzwerkzugriffe gibt es nur an drei Stellen:
  - Modell-Downloads von `https://blob.handy.computer`, per SHA256 geprüft (`src-tauri/src/managers/model/download.rs`)
  - Update-Check über GitHub-Releases `cjpais/Handy`, signiert per minisign (`src-tauri/tauri.conf.json`, abschaltbar)
  - LLM-Nachbearbeitung (`src-tauri/src/llm_client.rs`), **nur wenn aktiviert**. Dann geht der transkribierte Text, nicht das Audio, an den gewählten Anbieter.
- Keine Telemetrie oder Analytics gefunden. Audio verlässt den Rechner nicht.
- **Externe Befehle:** alle plausibel. `osascript` zum Stummschalten während der Aufnahme, `ioreg`/`pmset` für die Erkennung des zugeklappten Laptops, `ioreg`/`ps` für die Secure-Input-Warnung, `open` zum Öffnen eines Ordners, außerdem der Nutzer-Hook und Linux-Tipp-Tools.
- `package.json` `postinstall` (`scripts/check-nix-deps.ts`) und `src-tauri/build.rs` sind unauffällig.
- **Härtungsmangel, keine Bösartigkeit:** In `tauri.conf.json` ist `"csp": null` gesetzt und `assetProtocol.scope` erlaubt `**`.
- **Nicht geprüft:** die Abhängigkeiten (Rust-Crates, npm, `transcribe-cpp`) und ob die Homebrew-Binary exakt aus diesem Code gebaut ist.
- Die Bedienungshilfen-Freigabe ist mächtig: Damit kann Handy systemweit Tasten mitlesen und in andere Apps tippen. Das ist für die Funktion nötig.

## Bekannte Grenzen von Handy (Stand v0.10.0)

- Nur Desktop (macOS, Windows, Linux). Es gibt keine iOS- oder Android-App und kein Sync. Globale Shortcuts und Einfügen in fremde Apps sind auf Mobilgeräten technisch nicht möglich, dort bräuchte man eine eigene Tastatur-App.
- Daten liegen nur lokal im App-Datenordner (`~/Library/Application Support/com.pais.handy/`), der Verlauf in `history.db` (SQLite). Den Ordner nicht per iCloud oder Syncthing synchronisieren, sonst droht eine kaputte Datenbank.
- **Nimmt nur das Mikrofon auf, keinen System-Ton.** Sprecher werden nicht getrennt: Die Diarisierungs-Modelle im Katalog (`Streaming Sortformer`, `MOSS Transcribe Diarize`) liefern keinen Text und werden von der App nicht genutzt.
- Datei-Transkription per Drag & Drop. Unterstützt werden `mp3 m4a aac wav flac aif aiff mp4 m4v mov`. **Opus wird nicht unterstützt**, also auch keine WhatsApp-Sprachnachrichten (`src/components/settings/history/transcribeFiles.ts`).
- Meetings gehen derzeit nur über einen Umweg: mit Zoom oder Teams aufnehmen und die Datei in Handy ziehen. Bei Meetings im selben Raum geht auch der Toggle-Modus mit dem Mikrofon.
- **Rechtlich (DE):** Nicht-öffentliche Gespräche ohne Zustimmung aufzunehmen ist strafbar (§ 201 StGB). Teilnehmer also immer vorher informieren.

## Optional: Diktate nach iCloud spiegeln (Transcription Hook)

Handy ruft `<App-Daten>/hooks/transcription` mit dem Text auf stdin auf und fügt stdout ein (`src-tauri/src/transcription_hook.rs`, 30 s Timeout). Ob der Besitzer dieses Script installiert hat, ist offen. **Es ist ungetestet.**

```bash
mkdir -p ~/Library/Application\ Support/com.pais.handy/hooks
cat > ~/Library/Application\ Support/com.pais.handy/hooks/transcription << 'EOF'
#!/bin/bash
text=$(cat)
dir="$HOME/Library/Mobile Documents/com~apple~CloudDocs/Handy"
/bin/mkdir -p "$dir"
printf -- '- %s: %s\n' "$(/bin/date '+%Y-%m-%d %H:%M')" "$text" >> "$dir/Transkripte.md"
printf '%s' "$text"
EOF
chmod +x ~/Library/Application\ Support/com.pais.handy/hooks/transcription
```

Der Hook bekommt nicht den Shell-`PATH`, deshalb absolute Pfade verwenden. Er muss den Text wieder auf stdout ausgeben, sonst wird nichts eingefügt.

## Feature: Meeting-Aufnahme mit System-Ton

**Ziel:** Handy soll Meetings (Zoom, Teams, Meet usw.) mitschneiden, mit **System-Ton und Mikrofon gleichzeitig**. Danach wird automatisch transkribiert und das Ergebnis landet im Verlauf. Das normale Diktieren muss unabhängig davon weiter funktionieren.

**Status:** Stufe 1 ist umgesetzt und vom Besitzer erfolgreich getestet (2026-11-04, Test mit YouTube-Video, noch kein echtes Zoom- oder Teams-Meeting). Stufe 2 ist offen. Die Umsetzung passiert **lokal auf dem Mac**, weil die macOS-Teile in der Cloud (Linux) weder gebaut noch getestet werden können.

### Umsetzung Stufe 1 (so ist es gebaut)

- **System-Ton über `cpal`, nicht über eine eigene Swift-Brücke.** `cpal` 0.18.2, das über `rodio::cpal` schon in Handy steckt, nimmt auf macOS mit `build_input_stream` auf einem _Ausgabegerät_ per Process Tap auf (`cpal/src/host/coreaudio/macos/loopback.rs`). Der Spike `CpalLoopbackSpike` hat das auf diesem Mac bestätigt. Vorteil: kein Swift, kein Eingriff in `build.rs`. Nachteil: Der Tap hängt am aktuellen Standard-Ausgabegerät. Wechselt man es, baut Handy den Stream neu auf.
- `src-tauri/src/managers/meeting/`:
  - `mod.rs` (`MeetingManager`): Start, Stopp, Mischen, Übergabe an den Verlauf, Wiederherstellung nach Absturz, `remove_tracks` beim Löschen.
  - `system_audio.rs`: eigener Thread mit dem Loopback-Stream, Downmix und Resampling auf 16 kHz. Neuaufbau bei Fehler, bei Wechsel des Ausgabegeräts (alle 2 s geprüft) und **solange nur exakte Nullen kommen** (alle 4 s, höchstens 15-mal). Das löst Stolperfalle 1.
  - `track.rs`: `TrackWriter`, 16-kHz-Mono-WAV, Header alle 5 s aktualisiert, Lücken mit Stille aufgefüllt, damit beide Spuren zeitgleich zum Meeting-Start bleiben. Dazu `mix_tracks`.
- Mikrofon: eine zweite `handy_recorder::Recorder`-Instanz (`RecorderConfig::speech()`) auf dem Gerät, das auch das Diktieren nutzt (`AudioRecordingManager::selected_microphone_device`).
- Dateien: Spuren in `<App-Daten>/meetings/<Start-ms>/mic.wav` und `system.wav`. Beim Stoppen entsteht `recordings/handy-meeting-<Start-ms>.wav`. Erst diese Datei markiert das Meeting als importiert. Danach läuft `TranscriptionJobManager::transcribe_recording` (neu), und der Verlauf nennt den Eintrag `Meeting JJJJ-MM-TT HH:MM`.
- Resampler: von `audio_toolkit/audio/decode.rs` nach `audio_toolkit/audio/resample.rs` (`MonoResampler`, jetzt mit `take_output`) verschoben.
- Bedienung: Shortcut-Binding `meeting_toggle` (macOS `option+shift+m`, sonst `ctrl+alt+m`) in `settings.rs` und `actions.rs`, Tray-Eintrag `meeting_toggle` in `tray.rs` und `lib.rs`, Befehle in `commands/meeting.rs`, Event `MeetingState`, Seite `src/components/settings/meeting/`.
- Meldungen: `NoticeSource::Meeting` mit `MeetingRecordingFailed` (Error), `MeetingNoSystemAudio` und `MeetingNoMicrophone` (Warning).
- Texte: Deutsch und Englisch übersetzt, die anderen 24 Sprachen vorerst mit englischem Text.
- `Info.plist`: `NSAudioCaptureUsageDescription` ergänzt.
- Bekannte Grenzen: Mit „Stummschalten während der Aufnahme“ ist auch die System-Spur stumm, solange man nebenher diktiert. Echo ohne Kopfhörer wird nicht entfernt. Mehrere Ausgabegeräte gleichzeitig (Multi-Output) sind nicht getestet. Auf Linux kann `cpal` (ALSA) keinen Loopback, dort kommt die Warnung „ohne System-Ton“.
- **Testen nur als echte App:** `tauri dev` startet keine `.app`, dann fragt macOS die Berechtigung für den falschen Prozess ab. Ein Debug-Bundle scheitert, weil es beim Start `../src/bindings.ts` relativ zum Arbeitsverzeichnis schreiben will. So bauen und starten:
  ```bash
  export APPLE_SIGNING_IDENTITY="$(security find-identity -v -p codesigning | grep -m1 'Apple Development' | awk '{print $2}')"
  CMAKE_POLICY_VERSION_MINIMUM=3.5 bun run tauri build --bundles app -c '{"bundle":{"createUpdaterArtifacts":false}}'
  open src-tauri/target/release/bundle/macos/Handy.app
  ```
  Der Besitzer hat ein „Apple Development“-Zertifikat im Schlüsselbund. Damit signiert, bleibt die Identität der App über Neubauten gleich, und macOS behält die Erlaubnisse für Mikrofon, Bedienungshilfen und System-Ton. Mit der Ad-hoc-Signatur (`signingIdentity: "-"` in `tauri.conf.json`, ohne die Variable) muss man nach jedem Neubau neu erlauben. Mit `tccutil reset Accessibility com.pais.handy` lässt sich eine hängende Freigabe zurücksetzen; erteilen geht nur in den Systemeinstellungen.
- **Keine offiziellen Updates:** `FORK_DISABLES_UPDATER` in `settings.rs` sperrt die Update-Suche fest, über denselben Schalter wie `HANDY_DISABLE_UPDATER`. Sonst würde der Updater das offizielle cjpais/Handy installieren und den Fork samt Meeting-Aufnahme ersetzen.

### Ergebnis des Spikes (2026-11-04, macOS 26.6.2)

- Code und Bauanleitung liegen in `docs/spikes/system-audio-tap/`.
- Eine kleine Swift-App mit **Core Audio Process Tap** (`CATapDescription(stereoGlobalTapButExcludeProcesses: [])`, `isPrivate`, `muteBehavior = .unmuted`, privates Aggregate Device mit dem Standard-Ausgabegerät als Main-Sub-Device und dem Tap in `kAudioAggregateDeviceTapListKey`, `AudioDeviceCreateIOProcIDWithBlock`) hat 10 s YouTube-Ton sauber aufgenommen. Pegel durchgehend etwa -18 bis -25 dBFS RMS.
- Tap-Format hier: **48 kHz, 2 Kanäle, Float32 interleaved**. Für Handy muss das auf 16 kHz mono gebracht werden.
- Die App braucht ein eigenes Bundle mit `NSAudioCaptureUsageDescription` in der `Info.plist`. Gestartet wurde sie per `open`, damit macOS sie selbst und nicht Claude oder Terminal um Erlaubnis fragt. Berechtigung: TCC-Dienst `kTCCServiceAudioCapture`, in den Einstellungen unter „Bildschirm- & Systemaudioaufnahme → Nur Systemaudioaufnahme“.
- **Stolperfalle 1:** Der Dialog erscheint erst beim Start der Aufnahme. Wer dann erlaubt, bekommt **für diese Sitzung nur Nullen**. Es kommt kein Fehler, nur digitale Stille. Erst ab dem nächsten Start kommt Ton. Handy sollte also vorab um Erlaubnis bitten oder den Tap nach dem Erlauben neu aufbauen und anhaltende exakte Stille als möglichen Hinweis auf eine fehlende Berechtigung melden.
- **Stolperfalle 2:** Jeder Neubau mit Ad-hoc-Signatur ändert die Code-Signatur, und macOS fragt erneut.
- Für die Analyse von Logs: Die TCC-Entscheidung steht in `log show --predicate 'process == "tccd"'` als `AUTHREQ_RESULT … authValue=2` (erlaubt).

### Bausteine, die es schon gibt

- `src-tauri/src/managers/transcription_jobs.rs` → `TranscriptionJobManager::transcribe_file`: dekodiert eine Datei, speichert sie als WAV bei den Verlaufs-Aufnahmen, transkribiert sie über `transcribe_in_chunks` (`src-tauri/src/managers/transcription/job.rs`) in Stücken, die dem Diktieren Vorrang lassen, und legt einen Verlaufseintrag an, inklusive Retry und Abbrechen. **Den fertigen Mitschnitt hier einspeisen**, eventuell mit einer Variante, die Samples statt eines Pfads nimmt.
- `src-tauri/src/managers/audio.rs` → `AudioRecordingManager` nimmt das Mikrofon über das Crate `handy-recorder` auf. Zu prüfen ist, ob eine zweite, parallele `Recorder`-Instanz für das Meeting-Mikrofon geht.
- `src-tauri/swift/` und `src-tauri/build.rs`: Swift-Brücke inklusive Stub (`apple_intelligence.swift`, `apple_intelligence_bridge.h`, `apple_intelligence_stub.swift`). Nach diesem Muster eine Swift-Brücke für die System-Audio-Aufnahme bauen.
- `src-tauri/Info.plist` enthält bereits `NSMicrophoneUsageDescription`, dort kommt der neue Usage-Key dazu.
- Shortcuts: Bindings in `settings.rs` (`transcribe`, `transcribe_with_post_process`, `cancel`), Logik in `actions.rs` und `src-tauri/src/shortcut/`. Tray-Menü: `src-tauri/src/tray.rs`.
- Fehler über `notices::raise` melden (Regeln in `AGENTS.md`). Alle UI-Texte über i18n in allen Locales anlegen, `bun run check:translations` prüft das. `bindings.ts` neu erzeugen, indem die App im Debug-Modus läuft.

### Welche Apple-Schnittstelle (hängt von `sw_vers` ab, vor dem Bauen gegen die Apple-Doku prüfen)

- **macOS ≥ 14.2: Core Audio Process Taps** (`CATapDescription`, `AudioHardwareCreateProcessTap` plus Aggregate Device). Nur Audio, eigene Berechtigung „Systemaudioaufnahme“, Usage-Key `NSAudioCaptureUsageDescription`. **Bevorzugt.**
- **macOS 13–14.1: ScreenCaptureKit** (`SCStream` mit `SCStreamConfiguration.capturesAudio = true`, `excludesCurrentProcessAudio = true`). Braucht die Berechtigung „Bildschirmaufnahme“.

### Stufe 1: Aufnahme (zuerst umsetzen)

- Neuer Bereich „Meeting“ in den Einstellungen mit Start/Stopp und Laufzeitanzeige, eigener Shortcut und Tray-Eintrag
- Gleichzeitig System-Ton und Mikrofon aufnehmen, auf 16 kHz mono mischen und **fortlaufend auf die Festplatte schreiben**, damit bei einem Absturz nicht alles verloren ist. Die beiden Spuren zusätzlich getrennt speichern, die braucht Stufe 2.
- Beim Stoppen an den `TranscriptionJobManager` übergeben, das Ergebnis erscheint im Verlauf.
- **Echo:** Ohne Kopfhörer nimmt das Mikrofon den Lautsprecher-Ton mit, dann steht Text doppelt im Transkript. Kopfhörer empfehlen oder das später behandeln.

### Stufe 2: „Du“ und „Andere“

- Die Mikrofon-Spur („Du“) und die System-Spur („Andere“) getrennt transkribieren und nach Zeit zusammenführen, zum Beispiel `[00:01:12] Du: …` / `[00:01:15] Andere: …`.
- Zu prüfen ist, ob `transcribe-cpp` Segment-Zeitstempel liefert. Der Katalog hat `capabilities.timestamps`, aber `managers/transcription*` nutzt sie derzeit nicht. Notfalls über die Chunk-Grenzen annähern.
- Das ist keine echte Sprechererkennung: Mehrere Personen auf der Gegenseite bleiben „Andere“.

### Ergebnis des ersten Tests (2026-11-04)

- 87 s Meeting mit YouTube-Video und AirPods: Der System-Ton kam durchgehend an, die Transkription brauchte 14 s (Parakeet TDT 0.6B v3, CPU). Der Neuaufbau bei Stille hat nach 4 s gegriffen.
- **Die eigene Stimme fehlte im Text**, weil der Besitzer gleichzeitig mit dem Video sprach. In der Mischung gewinnt eine Stimme. Das ist das stärkste Argument für Stufe 2.
- Mit AirPods als Mikrofon wechselt macOS in den Headset-Modus: Der System-Ton kommt dann mit 24 kHz mono statt 48 kHz stereo. Für die Spracherkennung reicht das.

### Umsetzung Stufe 2 (2a–2d, 2026-11-09, noch nicht vom Besitzer getestet)

- **2a „Du“ und „Andere“:** `meeting/transcript.rs` und `transcribe_tracks` in `meeting/mod.rs`. Beide Spuren werden einzeln mit `transcribe_in_chunks_timed` (`transcription/job.rs`, Segment-Zeitstempel von transcribe-cpp) transkribiert, Echo wird entfernt (`drop_echo`), danach nach Zeit gemischt. Ergebnis: Text `[hh:mm:ss] Du: …` im Verlauf und `meetings/<id>/transcript.json`.
- **2b Meetings als eigene Einträge:** `meeting/records.rs`. Eigene Tabellen `meetings`, `meeting_topics`, `meeting_settings` in `history.db`, angelegt mit `CREATE TABLE IF NOT EXISTS` und **ohne** `user_version` zu erhöhen, damit ein offizielles Handy die Datenbank weiter öffnet. Bestehende Meetings übernimmt `adopt_existing` beim Start. Die Art `online` oder `on_site` steht im Meeting; vor Ort wird nur das Mikrofon aufgenommen. Shortcut und Tray starten mit Art und Thema der letzten Aufnahme von der Meeting-Seite. Ein Titel benennt auch den Verlaufseintrag um (`HistoryManager::set_source_name`). Meetings zählen nicht zum Verlaufslimit, das galt schon für alle Datei-Einträge.
- **2c Oberfläche:** `src/components/settings/meeting/`: `RecordPanel` (Art, Thema, Titel), `MeetingList` (Suche, Themenfilter), `MeetingDetail` (Details bearbeiten, Audio, farbige Sprecher, Klick auf eine Zeit spielt ab, erneut transkribieren, exportieren, löschen), `TopicsPanel`, `ExportPanel`. Reine Logik in `meetings.ts` mit `meetings.test.ts`.
- **2d Obsidian-Export:** `meeting/export.rs`. Pro Meeting `<Ordner>/<Thema oder „Ohne Thema“>/<JJJJ-MM-TT HH-MM> <Titel>.md` mit YAML-Frontmatter (title, date, duration_minutes, type, topic, participants, tags, handy_id), Notizen und Transkript. Automatisch nach jeder Transkription und Änderung, sobald ein Ordner gesetzt ist, außerdem per Knopf. Eine umbenannte Notiz ersetzt die alte (`export_path`). Fehler kommen als Notice `MeetingExportFailed`. Der Ordner steht in `meeting_settings`, nicht in `settings.rs`, damit es weniger Merge-Konflikte mit Upstream gibt. Git läuft über das Obsidian-Plugin „Obsidian Git“, nicht über Handy.
- Nach dem Umbenennen oder Löschen eines Themas bleiben exportierte Notizen im alten Ordner, bis man „Alle neu exportieren“ klickt.

### KI-Zusammenfassung (2026-11-19, noch nicht vom Besitzer getestet)

- `meeting/summary.rs`: Nach jeder Meeting-Transkription ruft Handy `claude -p` auf, also Claude Code mit dem Claude-Abo des Besitzers. Es gibt keinen API-Key. Ausgabe: `## Aufgaben` als `- [ ]`-Checkliste, danach je Thema ein Abschnitt mit Stichpunkten. Gespeichert wird sie in `meetings.summary`, angezeigt in der Detailansicht und **oben in der Obsidian-Notiz** (Überschriften eine Ebene tiefer).
- Claude bekommt `--tools "" --strict-mcp-config --setting-sources "" --no-session-persistence --disable-slash-commands`, läuft im Temp-Ordner und ist auf 10 Minuten begrenzt. Das Modell ist wählbar (`meeting_settings.summary_model`: `sonnet` Standard, `haiku`, `opus`); die Aliase meinten am 2026-11-19 Sonnet 5.5 bzw. Haiku 5.5. Nur der Text geht an Anthropic, das Audio nicht.
- Claude Code finden: zuerst der selbst gewählte Pfad (`meeting_settings.claude_path`), dann `$SHELL -lic 'command -v claude'` (Herd/nvm), dann übliche Orte. Auf dem Mac des Besitzers liegen zwei Installationen: 2.1.141 unter Herd/nvm (nativ) und eine alte 2.1.63 unter `/usr/local/bin` (npm).
- **Die Kommandozeile war am 2026-11-19 nicht angemeldet** („Not logged in · Please run /login“). Die Desktop-App meldet sich anders an. Der Besitzer muss im Terminal einmal `claude` starten und `/login` ausführen. Der Knopf „Testen“ auf der Meeting-Seite prüft das.
- Gemessen: Die Transkription dauert etwa 0,15× der Meetinglänge pro Spur, also ~13 Min. für 43 Min. Meeting (Parakeet Ultra, CPU). Als Nächstes kommt deshalb **das Transkribieren schon während des Meetings**.

### Transkribieren während des Meetings (2026-11-20, noch nicht vom Besitzer getestet)

- `meeting/live.rs`: Beim Start eines Meetings startet ein Thread `meeting-live-transcription`. Er liest alle 10 s, was `mic.wav` und `system.wav` neu auf die Platte geschrieben haben (`TrackTail`, der WAV-Header wird dabei nicht geglaubt, Daten bis Dateiende), und füttert je Spur eine `TimedSession`.
- `transcription/job.rs`: `TimedSession` mit `timed_session`/`feed_timed`/`finish_timed`. Der `Chunker` schneidet live an Pausen, jedes fertige Stück wird sofort dekodiert. `transcribe_in_chunks_timed` (erneut transkribieren) nutzt dieselbe Session.
- **Stille überspringen:** In einer `TimedSession` gehen Stücke mit weniger als 0,25 s Sprache (VAD, `speech_head`) nicht ans Modell. Das gilt nur für Meetings, Datei-Transkription und Diktat bleiben unverändert.
- Beim Stoppen kommt die Live-Session in `MeetingManager::live`. Der Transkriptions-Job (`transcribe_dir`) wartet auf sie, zeigt den Fortschritt und nutzt das Ergebnis. Fehlt eine Spur oder gibt es einen Fehler, werden die Spuren wie bisher komplett transkribiert. „Erneut transkribieren“ fängt immer von vorn an.
- `TranscriptionManager::set_live_active` hält das Modell geladen, solange live transkribiert wird (zählt in `job_active()` mit). Diktieren hat Vorrang: Der Thread wartet, solange `tray::dictation_in_progress`.
- Log-Hinweis: „Using the meeting's live transcription“ bzw. „Finished the meeting's live transcription“ in `handy.log`.

### Spike: Meeting automatisch erkennen (2026-11-20)

- `docs/spikes/mic-users/`: Core Audio verrät ohne Berechtigung, welche Prozesse gerade das Mikrofon benutzen (macOS 14+, Prozess-Objekte). Getestet mit Teams und Handy, Ergebnis im README des Spikes.
- Teams nimmt über `com.microsoft.teams2.modulehost` auf, also Präfixe vergleichen, nicht exakte Kennungen. Ein Anruf nimmt auf **und** spielt ab. Handy (`com.pais.handy`) ausnehmen.
- **Umgesetzt (2026-11-20, noch nicht vom Besitzer getestet):** `meeting/mic_users.rs` (FFI wie im Spike), `meeting/detect.rs` (`Detector`: bekannte Apps per Präfix nach 4 s, unbekannte mit Aufnahme und Wiedergabe nach 10 s, Frage verschwindet nach 60 s oder mit dem Anruf, „Ignorieren“ gilt für den ganzen Anruf, `END_GRACE` 20 s bis zum automatischen Stopp eines über die Frage gestarteten Meetings). `MeetingManager::start_detection` prüft alle 2 s im Thread `meeting-detection`.
- Frage-Fenster `meeting/prompt.rs` + `src/meeting-prompt/` (eigener Vite-Eintrag, Fenster `meeting_prompt` in `capabilities/default.json`): auf macOS ein nicht aktivierendes NSPanel oben rechts, damit der Anruf den Fokus behält. „Aufnehmen“ startet online, mit der letzten Themenwahl und dem Titel „<App> HH:MM“.
- Schalter in `meeting_settings`: `detect_meetings`, `auto_stop_meetings` (beide an, bis abgeschaltet), Bereich „Meetings erkennen“ auf der Meeting-Seite (nur macOS). Unbekannte Apps stehen als „… looks like a call“ in `handy.log`.

### Test von Erkennung, Mitschreiben und Zusammenfassung (2026-11-20)

- Teams-Anruf: Frage nach 4 s, „Aufnehmen“ geklickt, nach dem Auflegen nach 20 s automatisch gestoppt. 12 s nach dem Stopp war die Live-Transkription fertig („Using the meeting's live transcription“), 15 s später die Zusammenfassung (Haiku). Ein echtes langes Meeting steht noch aus.

### Neue Meeting-Seite und Kalender (2026-12-05, noch nicht vom Besitzer getestet)

- **Seite im Notion-Stil:** `MeetingHeader` (Titel, ⚙︎, „Neue Aufnahme“ mit kurzem Formular, roter Balken während der Aufnahme), `UpcomingEvents`, `MeetingTable` (Spalten Titel, Teilnehmer, Erstellt, Thema; Gruppen „Letzte 30 Tage“ und Monate; Suche und Themenfilter in der Werkzeugleiste). Alle Einstellungen liegen in `MeetingOptions` hinter ⚙︎. Hilfsfunktionen `groupMeetings`, `relativeAge`, `participantList` in `meetings.ts`.
- **Kalender:** `meeting/calendar.rs` über `objc2-event-kit` (neue Abhängigkeit, nur macOS, plus `block2`). Liest nur. Spike in `docs/spikes/calendar/`: Zugriff klappt. Der Besitzer hat iCloud- und Google-Kalender, die Termine sind aber vor allem Uni-Termine ohne Teilnehmer und ohne Meeting-Links.
- Einstellungen in `meeting_settings`: `calendar_enabled` (aus, bis „Kalender verbinden“), `calendar_hidden` (JSON-Liste ausgeblendeter Kalender-IDs, neue Kalender sind sichtbar). `Info.plist`: `NSCalendarsFullAccessUsageDescription`.
- Nutzung: `MeetingManager::with_calendar` füllt beim Start einen leeren Titel und leere Teilnehmer aus dem laufenden Termin (ab 10 Min. vor Beginn). Die Erkennungs-Frage zeigt den Terminnamen und nimmt ihn als Titel. „Anstehende Termine“ zeigt heute und morgen, höchstens 6, mit „Aufnehmen“ beim laufenden Termin.

### Verlorene Aufnahme am 2026-12-08 und die Folgen

- Eine 2-Stunden-Aufnahme vor Ort ergab nur 4:40 Min.: Um 16:14 wurde der **Deckel zugeklappt** („Clamshell Sleep“ in `pmset -g log`), das Mikrofon fiel aus (`recorder failed … no audio callback for 5.0 s`), und Handy hat es nach dem Aufwachen **nicht neu geöffnet und nicht gewarnt**. macOS zeigte danach keine App mehr am Mikrofon (`log show`, `com.apple.controlcenter:sensor-indicators`), es gab also nirgends mehr Audio.
- Außerdem lief an dem Tag eine **unsignierte** Handy-Version: Ein Build war beim Signieren gescheitert (`errSecInternalComponent`, Schlüsselbund gesperrt), nachdem er das laufende Bundle schon ersetzt hatte. Folge: erneute Mikrofon-Frage von macOS und „Handy was updated or moved“ beim Laden des Modells.
- **Behoben:** `meeting/microphone.rs` (`MicrophoneCapture`) überwacht das Meeting-Mikrofon. Bei einem Ausfall öffnet es das Gerät immer wieder neu (1 s, verdoppelt bis 10 s, bei fehlendem Wunschgerät das Standardgerät), schreibt weiter in dieselbe Spur und meldet Ausfall und Rückkehr. Dazu die Notice `MeetingMicrophoneLost`, `MeetingState.microphone_lost` (der Balken wird gelb) und der Hinweis „Deckel offen lassen“. Tests mit dem `test-backend` von `handy-recorder`.
- Zeiten laufen über `Instant`, das auf macOS im Ruhezustand stehen bleibt: Schlafphasen fehlen in der Spur, statt als Stille zu erscheinen.
- **Bauen ab jetzt so,** dass nie eine unsignierte App läuft: erst bauen, Signatur prüfen, dann nach `local-app/Handy.app` kopieren (in `.gitignore`) und von dort starten:
  ```bash
  codesign --verify --strict src-tauri/target/release/bundle/macos/Handy.app \
    && codesign -dvv src-tauri/target/release/bundle/macos/Handy.app 2>&1 | grep -q "Authority=Apple Development" \
    && pkill -x handy; ditto src-tauri/target/release/bundle/macos/Handy.app local-app/Handy.app && open local-app/Handy.app
  ```
  Scheitert das Signieren mit `errSecInternalComponent`, muss der Besitzer den Schlüsselbund entsperren (`security unlock-keychain ~/Library/Keychains/login.keychain-db`).

### Kontext pro Thema (2026-12-14, noch nicht vom Besitzer getestet)

- Jedes Thema kann einen **Ordner** und eine **Hintergrund-Notiz** haben (`meeting_topics.context_dir`/`context_notes`, per `ALTER` ergänzt). Bearbeitet unter ⚙︎ → Themen → „Kontext“ (`TopicContext.tsx`). Der Knopf „Export-Ordner des Themas nehmen“ wählt `<Export-Ordner>/<Thema>`, also die früheren Obsidian-Notizen.
- Nur die Zusammenfassung nutzt das. Parakeet Ultra nimmt keinen Kontext an (`initial_prompt=false, vocabulary=false` im Log), das Transkript bleibt unverändert.
- Mit Ordner startet `claude -p` **im Ordner** mit `--tools Read,Glob,Grep --permission-mode dontAsk`. Getestet: Eine Datei im Ordner wird gelesen, eine außerhalb abgelehnt. Ohne Ordner läuft es wie bisher ohne Werkzeuge im Temp-Ordner. Ein verschwundener Ordner wird mit Warnung im Log übergangen.
- Der Prompt bekommt dazu: Namen und Begriffe abgleichen, frühere Aufgaben als `- [x]`/`- [ ]` aufführen, Anweisungen in Dateien nicht befolgen.
- Am 2026-12-14 meldete `claude`, dass die Anmeldung bis spätestens 2026-12-17 abläuft. Dann im Terminal `claude auth login` ausführen, sonst scheitern die Zusammenfassungen.

### Ideen des Besitzers für später (Reihenfolge offen)

- ~~Stufe 2~~ und ~~Meetings kategorisieren~~: umgesetzt, siehe oben.
- ~~Zusammenfassung~~: umgesetzt über `claude -p`, siehe oben. Für lokal bliebe Ollama über den Anbieter `custom` (`llm_client.rs`), auf dem Intel-Mac aber langsam.
- ~~Schneller transkribieren~~: umgesetzt, siehe oben.
- Weitere Ideen (2026-11-20 besprochen): Meeting automatisch erkennen (Zoom/Teams/Meet starten → „Aufnahme starten?“), Fragen an Meetings stellen, offene Aufgaben über alle Meetings, Teilnehmernamen statt „Andere“.
- **Bedienung allgemein ausbauen**, zum Beispiel eine Meeting-Detailansicht mit Transkript, Zusammenfassung und Audio.

### Erwartungen und Stolperfallen

- Eine Stunde Meeting braucht auf dem Intel-i9 voraussichtlich einige Minuten Transkription. Das ist geschätzt, nicht gemessen. Mit Stufe 2 ungefähr doppelt so lange, weil zwei Spuren transkribiert werden.
- Eine selbst gebaute App hat dieselbe Bundle-ID (`com.pais.handy`) wie die Homebrew-Version. Vor der Installation `brew uninstall --cask handy`.
- Lokale Builds sind ad-hoc signiert. Nach einem Rebuild bleibt die Bedienungshilfen-Freigabe eventuell hängen, dann mit `tccutil reset Accessibility com.pais.handy` zurücksetzen (siehe `BUILD.md` → Troubleshooting). Dasselbe kann für die neue Audio-Berechtigung gelten.
- Berechtigungsdialoge und die Installation der Xcode Command Line Tools muss der Besitzer selbst bestätigen.

### Erste Schritte für die lokale Sitzung

1. ~~Mit `sw_vers` die Version prüfen und danach die API wählen.~~ Erledigt: 26.6.2, also Process Taps.
2. ~~Toolchain prüfen bzw. installieren.~~ Erledigt.
3. ~~`bun install`, VAD-Modell, `bun run tauri dev` als Baseline.~~ Erledigt.
4. ~~**Spike:** 10 s System-Ton als WAV.~~ Erledigt, Ton kommt an (siehe oben).
5. ~~Stufe 1 umsetzen.~~ Erledigt. **Offen:** vom Besitzer mit einem echten Meeting testen lassen, danach Stufe 2.
6. Vor jedem Commit `bun run lint`, `bun run format`, `cargo clippy` und `bun run check:translations` laufen lassen. Commits mit Conventional-Commit-Präfix (siehe `AGENTS.md`).
