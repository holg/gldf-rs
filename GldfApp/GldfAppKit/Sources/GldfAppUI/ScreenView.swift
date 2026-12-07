// A screen of shared Rust drawn with SwiftUI. One view per node kind; a
// node's view reads only its own box, so a reply redraws what it names.
import GldfAppKit
import SwiftUI
import UniformTypeIdentifiers

// the Rust library has a `Color` of its own (a luminaire's colour data);
// in this module the name is SwiftUI's
typealias Color = SwiftUI.Color

/// The whole screen. Put it in a ScrollView or a split view as the shell
/// likes; `viewport` hosts the engines a `viewport` node names. The file
/// dialogs its effects ask for come with it; its passing messages show
/// where the shell puts `.toasts(of: store)` (on what fills the window).
public struct ScreenView: View {
    let store: ScreenStore
    let viewport: ((String) -> AnyView)?
    /// Nodes (and what is in them) the shell shows elsewhere: the top
    /// panel's menus when they are in the Mac's menu bar.
    let skip: Set<String>

    public init(store: ScreenStore, viewport: ((String) -> AnyView)? = nil, skip: Set<String> = []) {
        self.store = store
        self.viewport = viewport
        self.skip = skip
    }

    public var body: some View {
        NodeView(id: store.rootId)
            .environment(store)
            .environment(\.viewportHost, viewport)
            .environment(\.skippedNodes, skip)
            // what the screen asks its shell for: file dialogs
            .modifier(ShellServices(store: store))
    }
}

private struct ViewportHostKey: EnvironmentKey {
    static let defaultValue: ((String) -> AnyView)? = nil
}

private struct SkippedNodesKey: EnvironmentKey {
    static let defaultValue: Set<String> = []
}

extension EnvironmentValues {
    var viewportHost: ((String) -> AnyView)? {
        get { self[ViewportHostKey.self] }
        set { self[ViewportHostKey.self] = newValue }
    }

    var skippedNodes: Set<String> {
        get { self[SkippedNodesKey.self] }
        set { self[SkippedNodesKey.self] = newValue }
    }
}

/// A node by its id.
struct NodeView: View {
    let id: String
    @Environment(ScreenStore.self) private var store
    @Environment(\.skippedNodes) private var skipped

    var body: some View {
        // a node that is not there yet draws when it comes
        let _ = store.generation
        if !skipped.contains(id), let box = store.box(id) {
            NodeBody(box: box)
        }
    }
}

/// A node's children, each kept as long as its id is in the list.
struct Children: View {
    let ids: [String]
    var body: some View {
        ForEach(ids, id: \.self) { NodeView(id: $0) }
    }
}

extension Tone {
    var color: Color? {
        switch self {
        case .normal: return nil
        case .muted: return .secondary
        case .accent: return .accentColor
        case .good: return .green
        case .warning: return .orange
        case .error: return .red
        }
    }
}

struct NodeBody: View {
    let box: NodeBox

    var body: some View {
        let node = box.node
        content(node)
            .disabled(!node.enabled)
            .opacity(node.enabled ? 1 : 0.5)
            .accessibilityIdentifier(node.id)
    }

    // every kind of the protocol, no default: a new kind does not compile
    // until it is drawn here
    @ViewBuilder
    private func content(_ node: UINode) -> some View {
        switch node.kind {
        case .screen: ScreenNode(node: node)
        case .split: SplitNode(node: node)
        case .section: SectionNode(node: node)
        case .stack: StackNode(node: node)
        case .tabs: TabsNode(node: node)
        case .list: ListNode(node: node)
        case .divider: Divider()
        case .number: NumberNode(node: node)
        case .choice: ChoiceNode(node: node)
        case .toggle: ToggleNode(node: node)
        case .text: TextNode(node: node)
        case .textArea: TextAreaNode(node: node)
        case .button: ButtonNode(node: node)
        case .filePick: FilePickNode(node: node)
        case .label: LabelNode(node: node)
        case .value: ValueNode(node: node)
        case .notice: NoticeNode(node: node)
        case .progress: ProgressNode(node: node)
        case .table: TableNode(node: node)
        case .card: CardNode(node: node)
        case .document: DocumentNode(node: node)
        case .graphic: GraphicNode(node: node)
        case .viewport: ViewportNode(node: node)
        case .dialog: DialogNode(node: node)
        case .unknown: EmptyView()
        }
    }
}

// MARK: layout

struct ScreenNode: View {
    let node: UINode
    @Environment(ScreenStore.self) private var store

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            let title = node.p.string("title")
            let actions = node.actions
            if !title.isEmpty || !actions.isEmpty {
                HStack {
                    Text(title).font(.title2.weight(.semibold))
                    Spacer()
                    ActionButtons(node: node.id, actions: actions)
                }
            }
            Children(ids: node.children)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .modifier(FileDrop(node: node.id, accept: node.p.strings("accept")))
    }
}

/// Files dropped on a screen that takes files: those it takes come to it
/// like picked ones.
struct FileDrop: ViewModifier {
    let node: String
    let accept: [String]
    @Environment(ScreenStore.self) private var store

    func body(content: Content) -> some View {
        if accept.isEmpty {
            content
        } else {
            content.onDrop(of: [.fileURL], isTargeted: nil) { providers in
                for provider in providers {
                    _ = provider.loadObject(ofClass: URL.self) { url, _ in
                        guard let url, ScreenStore.takes(accept, name: url.lastPathComponent) else { return }
                        DispatchQueue.main.async { store.picked(node, url: url) }
                    }
                }
                return true
            }
        }
    }
}

struct ActionButtons: View {
    let node: String
    let actions: [UIAction]
    @Environment(ScreenStore.self) private var store

    var body: some View {
        ForEach(actions) { action in
            Button {
                store.press(node, item: action.id)
            } label: {
                if action.icon.isEmpty { Text(action.title) } else { Text("\(action.icon) \(action.title)") }
            }
            .buttonStyle(.bordered)
            .tint(action.style == "danger" ? .red : nil)
            .disabled(!action.enabled)
        }
    }
}

struct SplitNode: View {
    let node: UINode
    @Environment(\.horizontalSizeClass) private var width

    var body: some View {
        // side panel and main area; one above the other on a narrow screen
        if width == .compact {
            VStack(alignment: .leading, spacing: 12) { Children(ids: node.children) }
        } else {
            HStack(alignment: .top, spacing: 16) {
                if let side = node.children.first {
                    ScrollView { NodeView(id: side).padding(.trailing, 4) }.frame(width: 320)
                }
                ForEach(node.children.dropFirst(), id: \.self) { NodeView(id: $0) }
            }
        }
    }
}

struct SectionNode: View {
    let node: UINode
    @Environment(ScreenStore.self) private var store
    @State private var localOpen: Bool?

    private var isOpen: Bool {
        if !node.p.bool("collapsible") { return true }
        // the screen's when it keeps it, else kept here
        if let owned = node.p["open"].bool { return owned }
        return localOpen ?? node.p.bool("start_open", default: true)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Divider()
            if node.p.bool("collapsible") {
                Button {
                    if let owned = node.p["open"].bool {
                        store.send { UIEvent.open(seq: $0, node: node.id, open: !owned) }
                    } else {
                        localOpen = !isOpen
                    }
                } label: {
                    HStack {
                        title
                        Spacer()
                        Image(systemName: isOpen ? "minus" : "plus").font(.caption2)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(.isHeader)
            } else {
                title.accessibilityAddTraits(.isHeader)
            }
            if isOpen {
                Children(ids: node.children)
            }
        }
    }

    private var title: some View {
        Text(node.label.uppercased())
            .font(.caption2)
            .kerning(1.6)
            .foregroundStyle(.secondary)
    }
}

struct StackNode: View {
    let node: UINode

    var body: some View {
        let tight = node.p.bool("tight")
        switch node.p.string("axis") {
        case "row":
            // (things side by side are no form, also inside one)
            if node.p.bool("wrap") {
                FlowLayout(spacing: tight ? 4 : 8) { Children(ids: node.children) }
                    .environment(\.inForm, false)
            } else {
                HStack(alignment: .center, spacing: tight ? 4 : 8) { Children(ids: node.children) }
                    .environment(\.inForm, false)
            }
        case "grid":
            // a form: each cell's control has its name over its field
            let column = CGFloat(node.p.double("min_column") ?? 160)
            LazyVGrid(columns: [GridItem(.adaptive(minimum: max(column, 60)), spacing: 8, alignment: .topLeading)], alignment: .leading, spacing: 8) {
                Children(ids: node.children)
            }
            .environment(\.inForm, true)
        default:
            VStack(alignment: .leading, spacing: tight ? 2 : 8) { Children(ids: node.children) }
        }
    }
}

struct TabsNode: View {
    let node: UINode
    @Environment(ScreenStore.self) private var store

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if node.options.count > 6 {
                // many pages: a wrapping row of buttons (a segmented control
                // would squeeze them past reading)
                FlowLayout(spacing: 4, stretch: false) {
                    ForEach(node.options) { option in
                        let on = option.key == node.p.string("value")
                        Button {
                            if !on { store.change(node.id, option.key) }
                        } label: {
                            Text(option.icon.isEmpty ? option.label : "\(option.icon) \(option.label)")
                                .font(.callout)
                                .lineLimit(1)
                                .padding(.horizontal, 10)
                                .padding(.vertical, 4)
                                .background(on ? Color.accentColor.opacity(0.18) : Color.primary.opacity(0.06), in: Capsule())
                                .foregroundStyle(on ? Color.accentColor : Color.primary)
                        }
                        .buttonStyle(.plain)
                        .disabled(!option.enabled)
                    }
                }
            } else {
                Picker(node.label, selection: Binding(
                    get: { node.p.string("value") },
                    set: { store.change(node.id, $0) }
                )) {
                    ForEach(node.options) { Text($0.label).tag($0.key) }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
            }
            Children(ids: node.children)
        }
    }
}

struct ListNode: View {
    let node: UINode

    var body: some View {
        LazyVStack(alignment: .leading, spacing: 8) {
            Children(ids: node.children)
            if node.children.isEmpty, !node.p.string("empty").isEmpty {
                Text(node.p.string("empty")).foregroundStyle(.secondary)
            }
        }
    }
}

// MARK: overlay

struct DialogNode: View {
    let node: UINode
    @Environment(ScreenStore.self) private var store
    @State private var shown = true

    var body: some View {
        // the dialog is in the tree: it is shown; closed by the user it
        // tells the screen, which takes it out
        Color.clear.frame(width: 0, height: 0)
            .sheet(isPresented: $shown, onDismiss: {
                store.send { UIEvent.dismiss(seq: $0, node: node.id) }
            }) {
                VStack(alignment: .leading, spacing: 12) {
                    Text(node.label).font(.headline)
                    ScrollView {
                        VStack(alignment: .leading, spacing: 8) { Children(ids: node.children) }
                    }
                    HStack {
                        Spacer()
                        ActionButtons(node: node.id, actions: node.actions)
                    }
                }
                .padding()
                .environment(store)
                .interactiveDismissDisabled(!node.p.bool("dismissable", default: true))
                .presentationDetents(node.p.string("presentation") == "modal" ? [.large] : [.medium, .large])
            }
    }
}
