// gldf-app on the Mac: the app shell of GldfAppUI in a window. Every tool
// is a shared screen of the Rust core; nothing here knows a tool.
//
//   swift run GldfAppMac [product.gldf | model.l3d …] [--route l3d] [--link "page=files"]
//                        [--lang de] [--developer] [--size 1200x800]
//                        [--seconds 4] [--shot out.png]
//                        [--send '{"node":"save","e":"press"}' …] [--step 1.5]
//
// Files are opened for the app. With --seconds the window closes by itself
// (and --shot saves a picture of it first): scripted runs. Each --send is an
// event as the protocol writes it, --step seconds apart.
import AppKit
import GldfAppKit
import GldfAppUI
import SwiftUI

struct Options {
    var files: [String] = []
    var route: String?
    var link = ""
    var lang: String?
    var developer = false
    var width: CGFloat = 1200
    var height: CGFloat = 800
    var seconds: Double?
    var shot: String?
    var sends: [String] = []
    var step: Double = 1.5

    init(_ arguments: [String]) {
        var args = arguments.dropFirst().makeIterator()
        while let arg = args.next() {
            switch arg {
            case "--route": route = args.next()
            case "--link": link = args.next() ?? ""
            case "--lang": lang = args.next()
            case "--developer": developer = true
            case "--seconds": seconds = args.next().flatMap(Double.init)
            case "--shot": shot = args.next()
            case "--send": if let event = args.next() { sends.append(event) }
            case "--step": step = args.next().flatMap(Double.init) ?? step
            case "--size":
                let parts = (args.next() ?? "").split(separator: "x").compactMap { Double($0) }
                if parts.count == 2 { (width, height) = (parts[0], parts[1]) }
            default:
                if arg.hasPrefix("-") { print("unknown argument \(arg)") } else { files.append(arg) }
            }
        }
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    var window: NSWindow?
    var shell: AppShell?

    func applicationDidFinishLaunching(_ notification: Notification) {
        let options = Options(CommandLine.arguments)
        let dark = NSApp.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        // (a scripted run starts as the app does the first time)
        let kept = options.seconds == nil
            ? KeptValues() : KeptValues(UserDefaults(suiteName: "gldf-app-scripted-\(UUID().uuidString)") ?? .standard)
        let shell = AppShell(lang: options.lang, dark: dark, developer: options.developer, kept: kept)
        NSApp.appearance = Self.appearance(shell.theme)
        shell.onTheme = { NSApp.appearance = Self.appearance($0) }
        NSApp.mainMenu = menu()
        // the editor of the file given last; the GLDF editor without one
        shell.go("gldf")
        for file in options.files where !shell.open(file: URL(fileURLWithPath: file)) {
            print("\(file): \(shell.note)")
        }
        if let route = options.route { shell.go(route, link: options.link) }
        self.shell = shell
        let hosting = NSHostingView(rootView: AppShellView(shell: shell))
        hosting.frame = NSRect(x: 0, y: 0, width: options.width, height: options.height)
        let window = NSWindow(
            contentRect: hosting.frame, styleMask: [.titled, .closable, .resizable, .miniaturizable, .fullSizeContentView],
            backing: .buffered, defer: false)
        window.title = "GLDF"
        window.toolbarStyle = .unified
        window.contentView = hosting
        window.center()
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        self.window = window
        print("tools: \(shell.tools.map(\.route).joined(separator: ", ")); showing \(shell.route ?? "nothing")")
        var at = 0.8
        for event in options.sends {
            DispatchQueue.main.asyncAfter(deadline: .now() + at) { shell.shownStore?.send(json: event) }
            at += options.step
        }
        guard let seconds = options.seconds else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + seconds) {
            if let route = shell.route, let store = shell.store(for: route) {
                print("screen \(route): \(store.nodeCount) nodes, unknown kinds \(store.unknownKinds)")
            }
            if let path = options.shot, let rep = hosting.bitmapImageRepForCachingDisplay(in: hosting.bounds) {
                hosting.cacheDisplay(in: hosting.bounds, to: rep)
                if let png = rep.representation(using: .png, properties: [:]) {
                    try? png.write(to: URL(fileURLWithPath: path))
                    print("shot: \(path)")
                }
            }
            exit(0)
        }
    }

    func application(_ sender: NSApplication, open urls: [URL]) {
        for url in urls { shell?.open(file: url) }
    }

    @objc func openFile() {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = false
        if panel.runModal() == .OK, let url = panel.url { shell?.open(file: url) }
    }

    /// The menu bar: the app's, File › Open, Edit (text fields need it), Window.
    private func menu() -> NSMenu {
        func holding(_ menu: NSMenu) -> NSMenuItem {
            let item = NSMenuItem(title: menu.title, action: nil, keyEquivalent: "")
            item.submenu = menu
            return item
        }
        let main = NSMenu()
        let app = NSMenu(title: "GLDF")
        app.addItem(NSMenuItem(title: "Hide GLDF", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h"))
        app.addItem(.separator())
        app.addItem(NSMenuItem(title: "Quit GLDF", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q"))
        main.addItem(holding(app))
        let file = NSMenu(title: "File")
        let open = NSMenuItem(title: "Open…", action: #selector(openFile), keyEquivalent: "o")
        open.target = self
        file.addItem(open)
        main.addItem(holding(file))
        let edit = NSMenu(title: "Edit")
        edit.addItem(NSMenuItem(title: "Undo", action: Selector(("undo:")), keyEquivalent: "z"))
        let redo = NSMenuItem(title: "Redo", action: Selector(("redo:")), keyEquivalent: "z")
        redo.keyEquivalentModifierMask = [.command, .shift]
        edit.addItem(redo)
        edit.addItem(.separator())
        edit.addItem(NSMenuItem(title: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x"))
        edit.addItem(NSMenuItem(title: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c"))
        edit.addItem(NSMenuItem(title: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v"))
        edit.addItem(NSMenuItem(title: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a"))
        main.addItem(holding(edit))
        let window = NSMenu(title: "Window")
        window.addItem(NSMenuItem(title: "Minimize", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m"))
        window.addItem(NSMenuItem(title: "Zoom", action: #selector(NSWindow.performZoom(_:)), keyEquivalent: ""))
        main.addItem(holding(window))
        NSApp.windowsMenu = window
        return main
    }

    static func appearance(_ theme: String) -> NSAppearance? {
        switch theme {
        case "dark": return NSAppearance(named: .darkAqua)
        case "light": return NSAppearance(named: .aqua)
        default: return nil
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }
}

setvbuf(stdout, nil, _IOLBF, 0)
MainActor.assumeIsolated {
    let app = NSApplication.shared
    app.setActivationPolicy(.regular)
    let delegate = AppDelegate()
    app.delegate = delegate
    app.run()
}
