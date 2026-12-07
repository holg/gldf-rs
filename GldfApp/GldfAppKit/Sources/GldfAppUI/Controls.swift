// The controls: number, choice, toggle, text, button, file pick. A control
// shows what the user is doing (its draft) while they are at it and the
// node's value otherwise; values are formatted in Rust, never here.
import GldfAppKit
import SwiftUI
import UniformTypeIdentifiers

// MARK: number

struct NumberNode: View {
    let node: UINode

    var body: some View {
        switch node.p.string("widget") {
        case "slider": SliderControl(node: node)
        case "stepper": StepperControl(node: node)
        default: NumberField(node: node)
        }
    }
}

struct SliderControl: View {
    let node: UINode
    @Environment(ScreenStore.self) private var store
    /// Where the thumb is while it is dragged (the node's value waits).
    @State private var draft: Double?

    var body: some View {
        let value = node.p.double("value") ?? 0
        let low = node.p.double("min") ?? 0
        let high = max(node.p.double("max") ?? 100, low + 1e-9)
        let step = node.p.double("step")
        let live = node.p.bool("live")
        let position = Binding<Double>(
            get: { min(max(draft ?? value, low), high) },
            set: { moved in
                // snapped here (a stepped Slider draws a tick per step on
                // macOS); told only when the value is another one
                var new = moved
                if let step, step > 0 { new = min(max(low + ((moved - low) / step).rounded() * step, low), high) }
                guard new != draft else { return }
                draft = new
                if live { store.change(node.id, new, live: true) }
            })
        VStack(alignment: .leading, spacing: 2) {
            HStack(alignment: .firstTextBaseline) {
                Text(node.label).foregroundStyle(.secondary)
                Spacer(minLength: 8)
                Text(shown).monospacedDigit()
            }
            .font(.footnote)
            Slider(value: position, in: low...high, onEditingChanged: edited)
                .accessibilityLabel(node.label)
                .accessibilityValue(shown)
        }
    }

    private var shown: String {
        let unit = node.p.string("unit")
        return unit.isEmpty ? node.p.string("text") : "\(node.p.string("text")) \(unit)"
    }

    private func edited(_ editing: Bool) {
        guard !editing, let last = draft else { return }
        // let go: the final value, then the node's value shows again
        store.change(node.id, last)
        draft = nil
    }
}

/// A grid's cells are a form: a control's name stands over its field.
private struct InFormKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    var inForm: Bool {
        get { self[InFormKey.self] }
        set { self[InFormKey.self] = newValue }
    }
}

/// A control's name and its field: side by side, or the name on top in a
/// form's cell.
struct Named<Content: View>: View {
    let label: String
    @ViewBuilder var content: Content
    @Environment(\.inForm) private var inForm

    var body: some View {
        if inForm {
            VStack(alignment: .leading, spacing: 3) {
                if !label.isEmpty {
                    Text(label).foregroundStyle(.secondary).lineLimit(2)
                }
                HStack(spacing: 6) { content }
            }
        } else {
            HStack(spacing: 8) {
                if !label.isEmpty {
                    Text(label).foregroundStyle(.secondary)
                }
                content
            }
        }
    }
}

struct NumberField: View {
    let node: UINode
    @Environment(ScreenStore.self) private var store
    @Environment(\.inForm) private var inForm
    @State private var draft = ""
    @FocusState private var focused: Bool

    var body: some View {
        let error = node.p.string("error")
        Named(label: node.label) {
            TextField(node.label, text: $draft)
                .focused($focused)
                .multilineTextAlignment(inForm ? .leading : .trailing)
                .textFieldStyle(.roundedBorder)
                #if os(iOS)
                .keyboardType(.numbersAndPunctuation)
                #endif
                .overlay(RoundedRectangle(cornerRadius: 6).stroke(error.isEmpty ? Color.clear : Color.red))
                .onSubmit(commit)
                .accessibilityLabel(node.label)
                .help(error)
            if !node.p.string("unit").isEmpty {
                Text(node.p.string("unit")).foregroundStyle(.secondary)
            }
        }
        .font(.footnote)
        .onAppear { draft = node.p.string("text") }
        // the node's text shows unless the user is typing
        .onChange(of: node.p.string("text")) { _, text in if !focused { draft = text } }
        .onChange(of: focused) { _, now in
            if now {
                return
            }
            commit()
        }
    }

    private func commit() {
        if draft != node.p.string("text") {
            store.change(node.id, draft)
        }
    }
}

struct StepperControl: View {
    let node: UINode
    @Environment(ScreenStore.self) private var store

    var body: some View {
        let value = node.p.double("value") ?? 0
        let step = node.p.double("step") ?? 1
        Stepper {
            HStack {
                Text(node.label).foregroundStyle(.secondary)
                Spacer()
                Text(node.p.string("unit").isEmpty ? node.p.string("text") : "\(node.p.string("text")) \(node.p.string("unit"))")
                    .monospacedDigit()
            }
        } onIncrement: {
            store.change(node.id, value + step)
        } onDecrement: {
            store.change(node.id, value - step)
        }
        .font(.footnote)
    }
}

// MARK: choice

struct ChoiceNode: View {
    let node: UINode
    @Environment(ScreenStore.self) private var store
    @Environment(\.inForm) private var inForm

    var body: some View {
        let options = node.options
        let multi = node.p.bool("multi")
        switch node.p.string("widget") {
        case "segmented" where !multi && fitsSegments(options):
            labelled {
                Picker(node.label, selection: single) {
                    ForEach(options) { Text($0.label).tag($0.key) }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
            }
        case "segmented", "chips", "radio":
            VStack(alignment: .leading, spacing: 4) {
                if !node.label.isEmpty {
                    Text(node.label).font(.footnote).foregroundStyle(.secondary)
                }
                if node.p.string("widget") == "radio" {
                    VStack(spacing: 4) { optionButtons(options) }
                } else {
                    FlowLayout(spacing: 4, stretch: true) { optionButtons(options) }
                }
            }
        default:
            labelled {
                Picker(node.label, selection: single) {
                    // nothing chosen yet: no option is marked
                    if !options.contains(where: { $0.key == node.p.string("value") }) {
                        Text("").tag(node.p.string("value"))
                    }
                    ForEach(OptionGroup.of(options)) { group in
                        if group.name.isEmpty {
                            ForEach(group.options) { option in Text(option.label).tag(option.key) }
                        } else {
                            Section(group.name) {
                                ForEach(group.options) { option in Text(option.label).tag(option.key) }
                            }
                        }
                    }
                }
                .pickerStyle(.menu)
                .labelsHidden()
            }
        }
    }

    private var single: Binding<String> {
        Binding(get: { node.p.string("value") }, set: { store.change(node.id, $0) })
    }

    /// A native segmented control cuts long labels: only for short ones.
    private func fitsSegments(_ options: [UIOption]) -> Bool {
        options.count <= 5 && options.allSatisfy(\.enabled)
            && options.reduce(0) { $0 + $1.label.count } <= (node.label.isEmpty ? 34 : 22)
    }

    @ViewBuilder
    private func labelled<V: View>(@ViewBuilder _ control: () -> V) -> some View {
        if node.label.isEmpty {
            control()
        } else if inForm {
            // a form's cell: the name over the control
            VStack(alignment: .leading, spacing: 3) {
                Text(node.label).font(.footnote).foregroundStyle(.secondary).lineLimit(2)
                control().frame(maxWidth: .infinity, alignment: .leading)
            }
        } else {
            HStack(spacing: 8) {
                Text(node.label).font(.footnote).foregroundStyle(.secondary)
                    .frame(minWidth: 70, alignment: .leading)
                control().frame(maxWidth: .infinity, alignment: .trailing)
            }
        }
    }

    @ViewBuilder
    private func optionButtons(_ options: [UIOption]) -> some View {
        let multi = node.p.bool("multi")
        let chosen = Set(multi ? node.p.strings("values") : [node.p.string("value")])
        ForEach(options) { option in
            let on = chosen.contains(option.key)
            Button {
                if multi {
                    var keys = node.p.strings("values")
                    if let i = keys.firstIndex(of: option.key) { keys.remove(at: i) } else { keys.append(option.key) }
                    store.change(node.id, keys)
                } else {
                    store.change(node.id, option.key)
                }
            } label: {
                HStack(spacing: 6) {
                    // the colour an option stands for (a curve's, a series')
                    if let colour = protocolColor(option.color) {
                        // (ringed in white on a chosen chip: its fill may be the swatch's own colour)
                        RoundedRectangle(cornerRadius: 3).fill(colour)
                            .overlay(RoundedRectangle(cornerRadius: 3).stroke(
                                on ? Color.white.opacity(0.9) : Color.primary.opacity(0.25), lineWidth: on ? 1 : 0.5))
                            .frame(width: 12, height: 12)
                    }
                    Text(option.icon.isEmpty ? option.label : "\(option.icon) \(option.label)")
                        .font(.footnote)
                        .lineLimit(1)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .frame(maxWidth: .infinity)
                .background(on ? Color.accentColor : Color.secondary.opacity(0.14), in: RoundedRectangle(cornerRadius: 7))
                .foregroundStyle(on ? Color.white : Color.primary)
            }
            .buttonStyle(.plain)
            .disabled(!option.enabled)
            .opacity(option.enabled ? 1 : 0.4)
            .accessibilityAddTraits(on ? .isSelected : [])
        }
    }
}

// MARK: toggle

struct ToggleNode: View {
    let node: UINode
    @Environment(ScreenStore.self) private var store

    var body: some View {
        Toggle(isOn: Binding(
            get: { node.p.bool("value") },
            set: { store.change(node.id, $0) }
        )) {
            Text(node.label).font(.footnote)
        }
        #if os(macOS)
        .toggleStyle(node.p.string("widget") == "switch" ? AnyToggleStyle(SwitchToggleStyle()) : AnyToggleStyle(CheckboxToggleStyle()))
        #endif
    }
}

#if os(macOS)
/// Either of macOS's two toggle looks.
struct AnyToggleStyle: ToggleStyle {
    private let make: (Configuration) -> AnyView
    init<S: ToggleStyle>(_ style: S) { make = { AnyView(style.makeBody(configuration: $0)) } }
    func makeBody(configuration: Configuration) -> some View { make(configuration) }
}
#endif

// MARK: text

struct TextNode: View {
    let node: UINode
    @Environment(ScreenStore.self) private var store
    @State private var draft = ""
    @FocusState private var focused: Bool

    var body: some View {
        if node.p.string("input") == "date" {
            dateField
        } else {
            textField
        }
    }

    private var textField: some View {
        let error = node.p.string("error")
        return Named(label: node.label) {
            TextField(node.p.string("placeholder").isEmpty ? node.label : node.p.string("placeholder"), text: $draft)
                .focused($focused)
                .textFieldStyle(.roundedBorder)
                .overlay(RoundedRectangle(cornerRadius: 6).stroke(error.isEmpty ? Color.clear : Color.red))
                .onSubmit(commit)
                .help(error)
        }
        .font(.footnote)
        .onAppear { draft = node.p.string("value") }
        .onChange(of: node.p.string("value")) { _, value in if !focused { draft = value } }
        .onChange(of: draft) { _, text in
            if focused, node.p.bool("live") { store.change(node.id, text, live: true) }
        }
        .onChange(of: focused) { _, now in if !now { commit() } }
    }

    private func commit() {
        if draft != node.p.string("value") {
            store.change(node.id, draft)
        }
    }

    private static let day: DateFormatter = {
        let f = DateFormatter()
        f.calendar = Calendar(identifier: .gregorian)
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyy-MM-dd"
        return f
    }()

    private var dateField: some View {
        DatePicker(
            selection: Binding(
                get: { Self.day.date(from: node.p.string("value")) ?? Date() },
                set: { store.change(node.id, Self.day.string(from: $0)) }),
            displayedComponents: .date
        ) {
            Text(node.label).font(.footnote).foregroundStyle(.secondary)
        }
        .font(.footnote)
    }
}

struct TextAreaNode: View {
    let node: UINode
    @Environment(ScreenStore.self) private var store
    @State private var draft = ""
    @State private var pending: Task<Void, Never>?
    @FocusState private var focused: Bool

    var body: some View {
        let remarks = node.p["diagnostics"].array
        VStack(alignment: .leading, spacing: 4) {
            if !node.label.isEmpty {
                Text(node.label).font(.footnote).foregroundStyle(.secondary)
            }
            TextEditor(text: $draft)
                .focused($focused)
                .font(node.p.bool("mono") ? .system(.footnote, design: .monospaced) : .footnote)
                // as high as its rows: a longer text scrolls inside (a curve of five
                // hundred lines would push what is below it out of sight)
                .frame(height: CGFloat(max(node.p.double("rows") ?? 4, 3)) * 18)
                .overlay(RoundedRectangle(cornerRadius: 6).stroke(.secondary.opacity(0.3)))
            ForEach(Array(remarks.enumerated()), id: \.offset) { _, remark in
                Text("\(Int(remark.double("line") ?? 0))  \(remark.string("message"))")
                    .font(.caption)
                    .foregroundStyle(remark.string("level") == "warning" ? Color.orange : (remark.string("level") == "info" ? Color.secondary : Color.red))
            }
        }
        .onAppear { draft = node.p.string("text") }
        .onChange(of: node.p.string("text")) { _, text in if !focused { draft = text } }
        .onChange(of: draft) { _, text in
            // told after a pause in the typing, when the screen asks for it
            let wait = node.p.double("debounce_ms") ?? 0
            guard focused, wait > 0 else { return }
            pending?.cancel()
            pending = Task {
                try? await Task.sleep(nanoseconds: UInt64(wait * 1_000_000))
                if !Task.isCancelled { store.change(node.id, text, live: true) }
            }
        }
        .onChange(of: focused) { _, now in
            if !now {
                pending?.cancel()
                if draft != node.p.string("text") { store.change(node.id, draft) }
            }
        }
    }
}

// MARK: buttons

struct ButtonNode: View {
    let node: UINode
    @Environment(ScreenStore.self) private var store
    @State private var asking = false

    var body: some View {
        let menu = node.menu
        if menu.isEmpty {
            styled(Button(action: press) { title })
                .confirmationDialog(node.p.string("confirm"), isPresented: $asking, titleVisibility: .visible) {
                    Button(node.p.string("title"), role: node.p.string("style") == "danger" ? .destructive : nil) {
                        store.press(node.id)
                    }
                }
        } else {
            styled(Menu {
                // (a group's name stands above its items)
                ForEach(OptionGroup.of(menu)) { group in
                    if group.name.isEmpty {
                        ForEach(group.options) { item in entry(item) }
                    } else {
                        Section(group.name) { ForEach(group.options) { item in entry(item) } }
                    }
                }
            } label: { title })
        }
    }

    private func entry(_ item: UIOption) -> some View {
        Button(item.icon.isEmpty ? item.label : "\(item.icon) \(item.label)") {
            store.press(node.id, item: item.key)
        }
        .disabled(!item.enabled)
    }

    private var title: some View {
        let icon = node.p.string("icon")
        return Text(icon.isEmpty ? node.p.string("title") : "\(icon) \(node.p.string("title"))")
            .font(.footnote)
            .frame(maxWidth: node.p.string("style") == "link" ? nil : .infinity)
    }

    private func press() {
        if node.p.string("confirm").isEmpty {
            store.press(node.id)
        } else {
            asking = true
        }
    }

    @ViewBuilder
    private func styled<V: View>(_ view: V) -> some View {
        switch node.p.string("style") {
        case "primary": view.buttonStyle(.borderedProminent)
        case "danger": view.buttonStyle(.bordered).tint(.red)
        case "link": view.buttonStyle(.plain).foregroundStyle(Color.accentColor)
        case "plain": view.buttonStyle(.plain)
        default: view.buttonStyle(.bordered)
        }
    }
}

struct FilePickNode: View {
    let node: UINode
    @Environment(ScreenStore.self) private var store
    @State private var picking = false

    var body: some View {
        Button {
            picking = true
        } label: {
            Text(node.p.string("title")).font(.footnote).frame(maxWidth: .infinity)
        }
        .buttonStyle(.bordered)
        .fileImporter(isPresented: $picking, allowedContentTypes: [.data], allowsMultipleSelection: node.p.bool("multiple")) { result in
            guard case .success(let urls) = result else { return }
            // (the store keeps the file and gives the screen its bytes when asked)
            for url in urls { store.picked(node.id, url: url) }
        }
    }
}

/// Options that follow each other with the same group name (a menu shows
/// the name above them).
struct OptionGroup: Identifiable {
    let id: Int
    let name: String
    var options: [UIOption]

    static func of(_ options: [UIOption]) -> [OptionGroup] {
        var groups: [OptionGroup] = []
        for option in options {
            if let last = groups.indices.last, groups[last].name == option.group {
                groups[last].options.append(option)
            } else {
                groups.append(OptionGroup(id: groups.count, name: option.group, options: [option]))
            }
        }
        return groups
    }
}
