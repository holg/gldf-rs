// The app around the screens: the tools of the app core's catalogue beside
// the screen that is shown, files opened for the app, the language and the
// appearance. Nothing here knows a tool: what a tool shows and does is its
// screen in Rust (`gldf-rs-app`).
import Foundation
import GldfAppKit
import Observation
import SwiftUI
import UniformTypeIdentifiers

/// A tool of the catalogue.
public struct Tool: Identifiable, Equatable, Sendable {
    public let route: String
    public let title: String
    public let icon: String
    public let group: String
    public let about: String
    public var id: String { route }

    init(_ j: JSON) {
        route = j.string("route")
        title = j.string("title")
        icon = j.string("icon")
        group = j.string("group")
        about = j.string("about")
    }
}

/// A group of tools with its heading.
public struct ToolGroup: Identifiable, Equatable, Sendable {
    public let id: String
    public let title: String
    public let tools: [Tool]
}

/// The running app: which tool is shown, the screens that are open.
@MainActor
@Observable
public final class AppShell {
    /// The languages the screens are written in.
    public static let languages: [(code: String, name: String)] = [
        ("en", "English"), ("de", "Deutsch"), ("es", "Español"), ("fr", "Français"),
        ("it", "Italiano"), ("ru", "Русский"), ("zh", "中文"),
    ]
    /// What the app opens (the core tells them apart).
    public static let fileEndings = ["gldf", "l3d", "ldt", "ies", "xml"]

    public private(set) var groups: [ToolGroup] = []
    /// The tool that is shown.
    public var route: String?
    /// The luminaire a product is made from, by its name.
    public private(set) var luminaire: String?
    /// What happened last (a file that could not be opened).
    public private(set) var note = ""
    /// The appearance chosen: `light`, `dark`, or `system`.
    public private(set) var theme = "system"
    /// The language every screen is shown in.
    public private(set) var language: String
    /// Told when the appearance changes (the Mac sets its windows').
    @ObservationIgnored public var onTheme: ((String) -> Void)?
    /// Folders with the app's own files, looked in before the bundle's.
    @ObservationIgnored public var assetFolders: [URL] = []

    @ObservationIgnored private var env: ScreenEnv
    @ObservationIgnored private var stores: [String: ScreenStore] = [:]
    /// The link a screen is opened with the next time.
    @ObservationIgnored private var links: [String: String] = [:]
    @ObservationIgnored private let kept: KeptValues
    @ObservationIgnored private let developer: Bool

    /// `lang`: the language asked for; else the one kept, else the system's.
    public init(
        lang: String? = nil, dark: Bool, compact: Bool = false, developer: Bool = false, kept: KeptValues = KeptValues()
    ) {
        self.kept = kept
        self.developer = developer
        let stored = kept.all
        let theme = stored["theme"] ?? "system"
        self.theme = theme
        let asked = lang ?? stored["language"] ?? ScreenEnv.systemLanguage
        let code = Self.languages.contains { $0.code == asked } ? asked : "en"
        language = code
        env = ScreenEnv(lang: code, dark: Self.dark(theme, system: dark), compact: compact, stored: stored)
        readCatalog()
        luminaire = appLuminaireName()
    }

    /// The appearance for SwiftUI (`nil`: the system's).
    public var colorScheme: ColorScheme? {
        switch theme {
        case "dark": return .dark
        case "light": return .light
        default: return nil
        }
    }

    static func dark(_ theme: String, system: Bool) -> Bool {
        theme == "dark" ? true : theme == "light" ? false : system
    }

    /// The tools and their groups, in the language now.
    private func readCatalog() {
        guard let text = try? screenCatalog(env: env.json, developer: developer), let read = JSON.parse(text) else { return }
        let tools = read["tools"].array.map(Tool.init)
        groups = read["groups"].array.compactMap { group in
            let id = group.string("id")
            let mine = tools.filter { $0.group == id }
            return mine.isEmpty ? nil : ToolGroup(id: id, title: group.string("title"), tools: mine)
        }
    }

    public var tools: [Tool] { groups.flatMap(\.tools) }

    /// The store of what is shown (scripted runs send their events there).
    public var shownStore: ScreenStore? { route.flatMap { store(for: $0) } }

    /// The screen of a tool, opened when it is first shown and kept.
    public func store(for route: String) -> ScreenStore? {
        if let open = stores[route] { return open }
        var env = env
        env.stored = kept.all
        guard let session = try? openScreen(route: route, env: env.json, link: links[route] ?? "") else { return nil }
        let store = ScreenStore(session: session)
        store.kept = kept
        store.assetFolders = assetFolders + store.assetFolders
        store.onEffect = { [weak self] effect in
            // what a screen asks that is the app's: another screen
            guard let self, effect.fx == "navigate" else { return }
            self.go(effect.fields.string("route"), link: Self.link(effect.fields["link"]))
        }
        stores[route] = store
        return store
    }

    /// Pairs of a link as they are sent (`[["tab","graphics"]]`), as text.
    static func link(_ pairs: JSON) -> String {
        pairs.array.compactMap { pair -> String? in
            let kv = pair.array.compactMap(\.string)
            return kv.count == 2 ? "\(kv[0])=\(kv[1])" : nil
        }.joined(separator: "&")
    }

    /// Show a tool, in the state of a link (its screen is opened anew then).
    public func go(_ route: String, link: String = "") {
        if !link.isEmpty || stores[route] == nil {
            stores[route]?.close()
            stores[route] = nil
            links[route] = link
        }
        self.route = route
    }

    /// Open a file for the app and show the tool that works on it: the L3D
    /// editor for a 3D model, else the GLDF editor. True when it was opened.
    @discardableResult
    public func open(file url: URL, show: Bool = true) -> Bool {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        guard let bytes = try? Data(contentsOf: url) else {
            note = "\(url.lastPathComponent): could not be read"
            return false
        }
        do {
            let what = try appOpenFile(name: url.lastPathComponent, bytes: bytes)
            note = ""
            luminaire = appLuminaireName()
            if show { go(what == "model" ? "l3d" : "gldf") }
            return true
        } catch {
            note = "\(error)"
            return false
        }
    }

    /// Another appearance (the system switched to dark).
    public func setDark(_ dark: Bool) {
        guard env.dark != dark else { return }
        env.dark = dark
        for store in stores.values { store.setEnv(env) }
    }

    /// The appearance chosen: `light`, `dark` or `system`.
    public func setTheme(_ id: String) {
        guard ["light", "dark", "system"].contains(id) else { return }
        theme = id
        kept.set("theme", id)
        onTheme?(id)
    }

    /// Every screen and the tools' names in another language.
    public func setLanguage(_ code: String) {
        guard !code.isEmpty, code != env.lang else { return }
        env.lang = code
        language = code
        kept.set("language", code)
        env.stored = kept.all
        readCatalog()
        for store in stores.values { store.setEnv(env) }
    }
}

/// The app's window: the tools on the left, the screen beside them.
public struct AppShellView: View {
    let shell: AppShell
    /// Hosts the engines a screen's `viewport` names.
    let viewport: ((String) -> AnyView)?
    @Environment(\.colorScheme) private var scheme
    @State private var opening = false

    public init(shell: AppShell, viewport: ((String) -> AnyView)? = nil) {
        self.shell = shell
        self.viewport = viewport
    }

    public var body: some View {
        @Bindable var shell = shell
        return NavigationSplitView {
            List(selection: $shell.route) {
                ForEach(shell.groups) { group in
                    Section(group.title) {
                        ForEach(group.tools) { tool in
                            Label {
                                Text(tool.title)
                            } icon: {
                                Text(tool.icon)
                            }
                            .help(tool.about)
                            .tag(tool.route)
                            .accessibilityIdentifier("tool-\(tool.route)")
                        }
                    }
                }
            }
            .safeAreaInset(edge: .bottom) {
                VStack(alignment: .leading, spacing: 2) {
                    if let name = shell.luminaire {
                        Text(name).font(.footnote).foregroundStyle(.secondary).lineLimit(1)
                    }
                    if !shell.note.isEmpty {
                        Text(shell.note).font(.footnote).foregroundStyle(.orange).lineLimit(3)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(10)
            }
            .navigationTitle("GLDF")
            .navigationSplitViewColumnWidth(min: 200, ideal: 230, max: 320)
        } detail: {
            screen
        }
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button {
                    opening = true
                } label: {
                    Label("Open", systemImage: "folder")
                }
                .accessibilityIdentifier("shell-open")
            }
            ToolbarItem(placement: .primaryAction) {
                Menu {
                    ForEach(AppShell.languages, id: \.code) { language in
                        Button {
                            shell.setLanguage(language.code)
                        } label: {
                            if language.code == shell.language {
                                Label(language.name, systemImage: "checkmark")
                            } else {
                                Text(language.name)
                            }
                        }
                    }
                } label: {
                    Label(shell.language.uppercased(), systemImage: "globe")
                }
                .accessibilityIdentifier("shell-language")
            }
            ToolbarItem(placement: .primaryAction) {
                Menu {
                    ForEach(["system", "light", "dark"], id: \.self) { theme in
                        Button {
                            shell.setTheme(theme)
                        } label: {
                            Label(
                                theme.capitalized,
                                systemImage: theme == "dark" ? "moon" : theme == "light" ? "sun.max" : "circle.lefthalf.filled")
                        }
                    }
                } label: {
                    Label("Appearance", systemImage: "circle.lefthalf.filled")
                }
                .accessibilityIdentifier("shell-theme")
            }
        }
        .fileImporter(
            isPresented: $opening,
            allowedContentTypes: AppShell.fileEndings.compactMap { UTType(filenameExtension: $0) } + [.data]
        ) { picked in
            if case .success(let url) = picked { shell.open(file: url) }
        }
        .dropDestination(for: URL.self) { urls, _ in
            // (a screen's own file pickers take what is dropped on them)
            urls.reduce(false) { shell.open(file: $1) || $0 }
        }
        .background(.background)
        .preferredColorScheme(shell.colorScheme)
        .onChange(of: scheme, initial: true) { _, now in shell.setDark(now == .dark) }
    }

    @ViewBuilder private var screen: some View {
        if let route = shell.route, let store = shell.store(for: route) {
            ScrollView {
                ScreenView(store: store, viewport: viewport).padding(16)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(.background)
            .toasts(of: store)
            // (a tool's screen is another view, not the last one changed)
            .id(route)
        } else {
            ContentUnavailableView("GLDF", systemImage: "lightbulb", description: Text(shell.tools.first?.about ?? ""))
        }
    }
}
