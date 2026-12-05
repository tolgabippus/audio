// Spike: can an app read the Mac's calendars (EventKit), and what does a
// meeting look like there? Lists the calendars and the events from now to
// seven days ahead: title, time, attendees and whether a call link is in it.
import EventKit
import Foundation

let store = EKEventStore()
let done = DispatchSemaphore(value: 0)
var granted = false

store.requestFullAccessToEvents { ok, error in
    granted = ok
    if let error { print("Access error: \(error)") }
    done.signal()
}
done.wait()
print("Full access granted: \(granted)")
print("Authorization status: \(EKEventStore.authorizationStatus(for: .event).rawValue)")
guard granted else { exit(1) }

let calendars = store.calendars(for: .event)
print("\nCalendars (\(calendars.count)):")
for cal in calendars {
    print("  - \(cal.title) [\(cal.source.title), type \(cal.source.sourceType.rawValue)]")
}

let now = Date()
let start = Calendar.current.startOfDay(for: now)
let end = Calendar.current.date(byAdding: .day, value: 7, to: start)!
let events = store.events(matching: store.predicateForEvents(withStart: start, end: end, calendars: nil))
let formatter = DateFormatter()
formatter.dateFormat = "EEE dd.MM. HH:mm"
let linkWords = ["teams.microsoft", "zoom.us", "meet.google", "webex"]
print("\nEvents today to 7 days ahead (\(events.count)):")
for event in events.prefix(25) {
    let text = [event.notes ?? "", event.url?.absoluteString ?? "", event.location ?? ""].joined(separator: " ").lowercased()
    let link = linkWords.first { text.contains($0) } ?? "-"
    let people = (event.attendees ?? []).map { $0.name ?? $0.url.absoluteString }
    print("  \(formatter.string(from: event.startDate))–\(formatter.string(from: event.endDate).suffix(5))  \(event.title ?? "?")  [\(event.calendar.title)] allDay=\(event.isAllDay) attendees=\(people.count) \(people.prefix(4)) link=\(link)")
}
