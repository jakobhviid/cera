// An invitation as a calendar card above a message's body (docs/design/mac.md, 3.1; DESIGN.md, "Moving between the
// windows", 2; 10G3), drawn as GNOME draws its card: the event's title, its time in the person's zone (and where the
// organiser's zone differs), the strip of the person's own day with what overlaps outlined and said, the meeting by its
// service with Join, the place, the organiser and how many are invited, the calendar it is in, then why there are no
// answers, or Accept, Maybe and Decline and Show in Calendar. Every word, mark and place is the core's (InvitationCard,
// `cera_core::invitation_card`); an answer is the core's too: shown at once, held for the account's Undo Send delay with
// Undo beside it, then sent through the telling path every answer takes (`ConversationModel.answer`).
#if CERA_MAIL
import CeraClientBridge
import SwiftUI

/// The calendar part of a message: its card, or the line an attendee's answer says.
struct InvitationView: View {
    let model: ConversationModel
    let account: String
    let shown: ConversationModel.InvitationShown

    var body: some View {
        if let card = shown.card {
            InvitationCardView(model: model, account: account, card: card, shown: shown)
        } else if let line = shown.line {
            HStack(spacing: 8) {
                Image(systemName: "calendar").foregroundStyle(.secondary).accessibilityHidden(true)
                Text(line)
            }
            .accessibilityElement(children: .combine)
        }
    }
}

private struct InvitationCardView: View {
    let model: ConversationModel
    let account: String
    let card: InvitationCard
    let shown: ConversationModel.InvitationShown

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                Image(systemName: "calendar").foregroundStyle(.secondary).accessibilityHidden(true)
                Text(card.title).font(.headline).fixedSize(horizontal: false, vertical: true)
            }
            Text(card.when).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            if let there = card.there { Text(there).foregroundStyle(.secondary) }
            if let strip = card.strip { InvitationStrip(strip: strip) }
            if let meet = card.meet { InvitationMeet(model: model, account: account, card: card, meet: meet) }
            if let place = card.place { Text(place).foregroundStyle(.secondary) }
            Text(card.organiser).foregroundStyle(.secondary)
            if let calendar = card.calendar {
                HStack(spacing: 6) {
                    if let colour = card.calendarColour.flatMap(Color.init(hex:)) {
                        Circle().fill(colour).frame(width: 8, height: 8).accessibilityHidden(true)
                    }
                    Text(calendar).foregroundStyle(.secondary)
                }
            }
            if let changed = card.changed {
                // What an update from the organiser changed since the person last had the event.
                Label { Text(changed).fixedSize(horizontal: false, vertical: true) } icon: {
                    Image(systemName: "arrow.triangle.2.circlepath").accessibilityHidden(true)
                }
                .font(.callout)
                .foregroundStyle(.orange)
            }
            if let state = card.state { Text(state).font(.caption) }
            if !card.answers.isEmpty { InvitationAnswers(model: model, card: card, shown: shown) }
            if let held = shown.held { InvitationHeld(model: model, card: card, said: held.said) }
            if let said = shown.said { InvitationSaid(model: model, card: card, said: said, retry: shown.retry) }
            if card.remove != nil || card.show != nil || card.removed != nil {
                HStack(spacing: 8) {
                    if let remove = card.remove {
                        Button(remove.title) { model.remove(card.message) }
                            .help(card.removeTip ?? "")
                            .accessibilityHint(card.removeTip ?? "")
                    }
                    if let removed = card.removed { Text(removed).foregroundStyle(.secondary) }
                    if let show = card.show { Button(show.title) { model.show(card) } }
                }
                .padding(.top, 4)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(12)
        .background(.background, in: RoundedRectangle(cornerRadius: 8))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(.separator))
        .accessibilityElement(children: .contain)
        .accessibilityLabel(card.spoken)
    }
}

/// The person's answer in words, over Accept, Maybe and Decline as one segmented control: choosing another sends it.
/// Where the card offers Reply with a Note, its button opens the field under the answers; while it is open a choice only
/// picks the answer the note goes with, and Send sends both (the core counts the note and says when Send may go).
private struct InvitationAnswers: View {
    let model: ConversationModel
    let card: InvitationCard
    let shown: ConversationModel.InvitationShown
    @State private var noting = false
    @State private var chosen: String?
    @State private var text = ""

    private var given: String? { card.answers.first(where: \.on)?.act }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if let given = card.given { Text(given).foregroundStyle(.secondary) }
            Picker(card.answersLabel, selection: Binding(
                get: { noting ? chosen : given },
                set: {
                    guard let act = $0 else { return }
                    if noting {
                        chosen = act
                        model.noteTyped(text, answer: act, on: card.message)
                    } else {
                        model.answer(act, on: card.message)
                    }
                })
            ) {
                ForEach(card.answers, id: \.act) { answer in Text(answer.title).tag(Optional(answer.act)) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .fixedSize()
            .accessibilityLabel(card.answersLabel)
            if let note = card.note {
                Button { toggle(note) } label: { Label(note.title, systemImage: "arrowshape.turn.up.left") }
                    .buttonStyle(.borderless)
                    .accessibilityAddTraits(noting ? .isSelected : [])
                if noting { field(note) }
            }
        }
    }

    private func toggle(_ note: NoteField) {
        noting.toggle()
        if noting {
            // The note Proton holds, and the answer given, to change either.
            text = note.given
            chosen = given
            model.noteTyped(text, answer: chosen, on: card.message)
        }
    }

    private func field(_ note: NoteField) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            TextField(note.placeholder, text: $text)
                .textFieldStyle(.roundedBorder)
                .onChange(of: text) { _, now in
                    if now.count > Int(note.limit) { text = String(now.prefix(Int(note.limit))) }
                    model.noteTyped(text, answer: chosen, on: card.message)
                }
                .accessibilityLabel(note.title)
            Text(shown.note?.count ?? "").font(.caption).monospacedDigit().foregroundStyle(.secondary)
            Button(note.send) {
                guard let chosen else { return }
                model.answer(chosen, on: card.message, note: text)
                noting = false
            }
            .disabled(chosen == nil || shown.note?.ready != true)
        }
    }
}

/// An answer held: the core's words with who is told and when, and Undo while it waits.
private struct InvitationHeld: View {
    let model: ConversationModel
    let card: InvitationCard
    let said: String

    var body: some View {
        HStack(spacing: 8) {
            Text(said).fixedSize(horizontal: false, vertical: true)
            Button(card.undo) { model.undo(card.message) }.controlSize(.small)
        }
        .accessibilityElement(children: .contain)
    }
}

/// What the core said of an answer taken back or refused, with Try Again where Proton did not take it.
private struct InvitationSaid: View {
    let model: ConversationModel
    let card: InvitationCard
    let said: String
    let retry: String?

    var body: some View {
        HStack(spacing: 8) {
            Text(said).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            if let retry { Button(card.tryAgain) { model.answer(retry, on: card.message) }.controlSize(.small) }
        }
        .accessibilityElement(children: .contain)
    }
}

/// The meeting by its service, with Join (the prominent button from ten minutes before), never its link.
private struct InvitationMeet: View {
    let model: ConversationModel
    let account: String
    let card: InvitationCard
    let meet: MeetLine

    var body: some View {
        HStack(spacing: 8) {
            Image(meet.mark).resizable().frame(width: 16, height: 16).foregroundStyle(.secondary).accessibilityHidden(true)
            Text(meet.service).foregroundStyle(.secondary)
            if meet.prominent {
                Button(meet.join) { model.join(card, account: account) }.buttonStyle(.borderedProminent)
            } else {
                Button(meet.join) { model.join(card, account: account) }
            }
            if let soon = meet.soon { Text(soon).foregroundStyle(.secondary) }
        }
    }
}

/// The strip of the person's own day around the event: the hours faint, the events there in their calendars' colours,
/// those overlapping outlined in red, the event itself outlined over them, the ends' clock under it and the words under
/// that ("Overlaps “Design review”", else "Nothing else in your calendar then").
private struct InvitationStrip: View {
    let strip: DayStrip

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Canvas { context, size in
                let x = { (place: UInt32) in CGFloat(place) / 1000 * size.width }
                context.fill(Path(CGRect(origin: .zero, size: size)), with: .color(.primary.opacity(0.08)))
                for hour in strip.hours {
                    context.fill(Path(CGRect(x: x(hour).rounded(), y: 0, width: 1, height: size.height)), with: .color(.primary.opacity(0.2)))
                }
                for block in strip.blocks {
                    let colour = Color(hex: block.colour) ?? .secondary
                    let box = CGRect(x: x(block.start), y: 3, width: max(x(block.end) - x(block.start), 2), height: size.height - 6)
                    context.fill(Path(box), with: .color(colour.opacity(0.75)))
                    if block.clash {
                        context.stroke(Path(box.insetBy(dx: 1, dy: 1)), with: .color(.red), lineWidth: 2)
                    }
                }
                let own = CGRect(x: x(strip.ownStart), y: 0, width: max(x(strip.ownEnd) - x(strip.ownStart), 2), height: size.height)
                context.fill(Path(own), with: .color(.primary.opacity(0.25)))
                context.stroke(Path(own.insetBy(dx: 1, dy: 1)), with: .color(.primary.opacity(0.9)), lineWidth: 2)
            }
            .frame(height: 22)
            .padding(.top, 4)
            .accessibilityElement()
            .accessibilityLabel(strip.spoken)
            HStack {
                Text(strip.from)
                Spacer()
                Text(strip.to)
            }
            .font(.caption)
            .foregroundStyle(.secondary)
            .accessibilityHidden(true)
            Text(strip.words)
                .font(.caption)
                .foregroundStyle(strip.clash ? Color.orange : Color.secondary)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityHidden(true)
        }
    }
}
#endif
