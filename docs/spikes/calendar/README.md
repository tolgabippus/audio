# Spike: Termine aus dem macOS-Kalender (EventKit)

Prüft, ob eine App die Kalender des Macs lesen darf und wie ein Meeting dort aussieht: Kalender, Termine der nächsten 7 Tage, Teilnehmer, Meeting-Link. Grundlage für „Anstehende Termine“ und automatische Titel und Teilnehmer in Handy.

```bash
OUT="$TMPDIR/calendar-spike"
mkdir -p "$OUT/CalendarSpike.app/Contents/MacOS"
cp Info.plist "$OUT/CalendarSpike.app/Contents/Info.plist"
xcrun swiftc -O -target x86_64-apple-macos14.0 main.swift -o "$OUT/CalendarSpike.app/Contents/MacOS/CalendarSpike"
codesign --force --sign - "$OUT/CalendarSpike.app"
open -W --stdout "$OUT/spike.log" --stderr "$OUT/spike.log" "$OUT/CalendarSpike.app"
cat "$OUT/spike.log"
```

macOS fragt beim ersten Start nach dem Zugriff auf den Kalender (TCC-Dienst `kTCCServiceCalendar`, Systemeinstellungen → Datenschutz & Sicherheit → Kalender).
