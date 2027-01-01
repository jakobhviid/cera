// The toolbar's Invitations in Cera Calendar (DESIGN.md, "Invitations"): a button with the count waiting, as the
// sidebar's reading counts them (the sidebar's "invitations" row), and a popover listing each invitation as the core
// reads it from the store (CalendarRequest::Invitations): its title, when, who sent it, what an update changed and what
// it overlaps, the three answers, Show Invitation in Mail, and the row itself showing the event in the calendar (its
// tooltip says so).
// Every word and every rule is the core's (cera_core::calendar_invitations), as GNOME's popover draws them.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI

/// The toolbar button: the core's title and words for a screen reader, and its count where any wait.
struct InvitationsButton: View {
    let row: CalendarRow
    @Bindable var events = EventModel.shared

    var body: some View {
        Button { events.invitationsShown.toggle() } label: {
            Image(systemName: row.count > 0 ? "tray.full" : "tray")
                .overlay(alignment: .topTrailing) {
                    if row.count > 0 {
                        Text("\(row.count)").font(.caption2.monospacedDigit().weight(.semibold))
                            .padding(.horizontal, 3)
                            .background(Capsule().fill(Color.red))
                            .foregroundStyle(.white)
                            .offset(x: 8, y: -6)
                    }
                }
        }
        .help(row.spoken)
        .accessibilityLabel(row.spoken)
        .popover(isPresented: $events.invitationsShown, arrowEdge: .bottom) { InvitationsList(events: events) }
        .onChange(of: row.count) { if events.invitationsShown { events.readInvitations() } }
    }
}

private struct InvitationsList: View {
    let events: EventModel
    /// The rows' height, measured: a popover gives a scroll view no height of its own, so it is as tall as its rows
    /// up to 420 points, and scrolls beyond.
    @State private var rowsHeight: CGFloat = 80

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let invitations = events.invitations {
                Text(invitations.title).font(.headline).padding([.horizontal, .top], 12).padding(.bottom, 6)
                    .accessibilityAddTraits(.isHeader)
                if invitations.rows.isEmpty {
                    Text(invitations.empty).foregroundStyle(.secondary).padding(12)
                } else {
                    ScrollView {
                        VStack(alignment: .leading, spacing: 0) {
                            ForEach(Array(invitations.rows.enumerated()), id: \.element.key) { at, row in
                                if at > 0 { Divider() }
                                InvitationLine(row: row, events: events)
                            }
                        }
                        .onGeometryChange(for: CGFloat.self) { proxy in proxy.size.height } action: { rowsHeight = $0 }
                    }
                    .frame(height: min(rowsHeight, 420))
                }
            } else {
                ProgressView().controlSize(.small).padding(20)
            }
        }
        .frame(width: 360)
        .onAppear { events.readInvitations() }
    }
}

private struct InvitationLine: View {
    let row: InvitationRow
    let events: EventModel

    var body: some View {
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
                Spacer(minLength: 0)
                ForEach(row.acts, id: \.act) { act in
                    Button(act.title) { events.invitationAct(row.key, act: act.act) }
                        .buttonStyle(.borderless)
                        .disabled(!act.served)
                }
            }
            .controlSize(.small)
        }
        .padding(12)
        .accessibilityElement(children: .contain)
    }
}
#endif
