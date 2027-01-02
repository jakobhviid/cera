// Cera Calendar's Invitations in the sidebar, as Apple's Calendar shows its Inbox (DESIGN.md, "Invitations"; D-0081):
// the toolbar's pair by the window's buttons, the calendars and Invitations with the count waiting (the sidebar's
// "invitations" row, as the sidebar's reading counts them), and Invitations opening in the sidebar itself: each
// invitation as the core reads it from the store (CalendarRequest::Invitations), the sender's picture or initials in a circle, its
// title, when, who sent it, what an update changed and what it overlaps, the three answers, Show Invitation in Mail,
// and the row itself showing the event in the calendar (its tooltip says so).
// Every word and every rule is the core's (cera_core::calendar_invitations), as GNOME's popover draws them.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI

/// The toolbar's pair: the calendars, and Invitations with its count where any wait; each shows the sidebar with what it
/// names, or hides the sidebar where it shows that already.
struct SidebarPair: View {
    @Bindable var calendar: CalendarModel

    private var invitations: CalendarRow? { calendar.sidebar.first { $0.kind == "invitations" } }

    var body: some View {
        ControlGroup {
            Button { calendar.toggleSidebar(.calendars) } label: { Image(systemName: "calendar") }
                .help(CalendarWords.calendars)
                .accessibilityLabel(CalendarWords.calendars)
                .accessibilityAddTraits(calendar.sidebarShown && calendar.sidebarMode == .calendars ? .isSelected : [])
            Button { calendar.toggleSidebar(.invitations) } label: {
                HStack(spacing: 3) {
                    Image(systemName: "tray")
                    if let count = invitations?.count, count > 0 {
                        Text("\(count)").monospacedDigit()
                    }
                }
            }
            .help(invitations?.spoken ?? "")
            .accessibilityLabel(invitations?.spoken ?? "")
            .accessibilityAddTraits(calendar.sidebarShown && calendar.sidebarMode == .invitations ? .isSelected : [])
            .onChange(of: invitations?.count) { if calendar.sidebarShown, calendar.sidebarMode == .invitations { EventModel.shared.readInvitations() } }
        }
    }
}

/// Invitations in the sidebar: the core's heading, its rows, or what it says where none wait.
struct InvitationsSidebar: View {
    let events: EventModel

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let invitations = events.invitations {
                Text(invitations.title).font(.headline).padding(.horizontal, 14).padding(.top, 6).padding(.bottom, 6)
                    .accessibilityAddTraits(.isHeader)
                if invitations.rows.isEmpty {
                    Text(invitations.empty).foregroundStyle(.secondary).padding(.horizontal, 14).padding(.vertical, 8)
                    Spacer(minLength: 0)
                } else {
                    ScrollView {
                        VStack(alignment: .leading, spacing: 0) {
                            ForEach(Array(invitations.rows.enumerated()), id: \.element.key) { at, row in
                                if at > 0 { Divider().padding(.leading, 56) }
                                InvitationLine(row: row, events: events)
                            }
                        }
                    }
                }
            } else {
                ProgressView().controlSize(.small).frame(maxWidth: .infinity).padding(20)
                Spacer(minLength: 0)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .onAppear { events.readInvitations() }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(events.invitations?.title ?? "")
    }
}

private struct InvitationLine: View {
    let row: InvitationRow
    let events: EventModel

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            // The sender's picture: their contact's where the person has one, else their initials in a circle, as Apple's
            // Inbox shows who sent it.
            if let picture = row.picture.flatMap({ Data(base64Encoded: $0) }).flatMap({ NSImage(data: $0) }) {
                Image(nsImage: picture).resizable().scaledToFill()
                    .frame(width: 32, height: 32)
                    .clipShape(Circle())
                    .accessibilityHidden(true)
            } else {
                Text(row.initials)
                    .font(.callout.weight(.medium))
                    .frame(width: 32, height: 32)
                    .background(Color.accentColor.opacity(0.18), in: Circle())
                    .accessibilityHidden(true)
            }
            VStack(alignment: .leading, spacing: 6) {
                Button { events.invitationAct(row.key, act: "open-event") } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(row.title).font(.body.weight(.semibold))
                        Text(row.when).font(.callout)
                        Text(row.from).font(.caption).foregroundStyle(.secondary)
                        if let changed = row.changed { Text(changed).font(.caption).foregroundStyle(.orange) }
                        // What it overlaps among the person's own events, in the core's words.
                        if let overlaps = row.overlaps {
                            Label(overlaps, systemImage: "calendar.badge.exclamationmark").font(.caption).foregroundStyle(.secondary)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help(row.tip)
                .accessibilityLabel(row.spoken)
                .accessibilityHint(row.tip)
                HStack(spacing: 6) {
                    ForEach(row.answers, id: \.act) { answer in
                        Button(answer.title) { events.invitationAct(row.key, act: answer.act) }
                            .buttonStyle(.bordered)
                            .tint(answer.on ? .accentColor : nil)
                            .accessibilityAddTraits(answer.on ? .isSelected : [])
                    }
                }
                .controlSize(.small)
                ForEach(row.acts, id: \.act) { act in
                    Button(act.title) { events.invitationAct(row.key, act: act.act) }
                        .buttonStyle(.link)
                        .font(.caption)
                        .disabled(!act.served)
                }
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .accessibilityElement(children: .contain)
    }
}
#endif
