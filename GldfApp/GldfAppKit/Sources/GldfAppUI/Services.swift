// What the Apple shell does for a screen whoever hosts it: the clipboard, a
// page to open, small values kept between runs, passing messages, and the
// file dialogs (asked for here, shown by `ScreenView`). What is left for
// the app: a report (`ScreenStore.makeReport`), another screen to go to,
// a fragment's intents.
import Foundation
import SwiftUI
import UniformTypeIdentifiers

#if canImport(AppKit)
import AppKit
#elseif canImport(UIKit)
import UIKit
#endif

/// The small values screens keep between runs (a setting, a draft): the
/// app's defaults, under a prefix of their own.
public struct KeptValues: @unchecked Sendable {
    public static let prefix = "gldf-app.kept."
    let defaults: UserDefaults

    public init(_ defaults: UserDefaults = .standard) {
        self.defaults = defaults
    }

    /// All of them, as a screen's environment gets them.
    public var all: [String: String] {
        var found: [String: String] = [:]
        for (name, value) in defaults.dictionaryRepresentation() where name.hasPrefix(Self.prefix) {
            if let text = value as? String { found[String(name.dropFirst(Self.prefix.count))] = text }
        }
        return found
    }

    public func set(_ key: String, _ value: String?) {
        if let value {
            defaults.set(value, forKey: Self.prefix + key)
        } else {
            defaults.removeObject(forKey: Self.prefix + key)
        }
    }
}

/// A passing message of a screen.
public struct Toast: Identifiable, Equatable, Sendable {
    public let id: Int
    public let text: String
    public let tone: Tone
}

/// A file the screen wants saved or shared: the view shows the dialog.
public struct FileToExport: Identifiable, Equatable, Sendable {
    public let id: Int
    public let name: String
    public let mime: String
    public let data: Data
    /// Shared (the system's share sheet) rather than saved.
    public let share: Bool
}

/// Files the screen asks the user for: the view shows the dialog, what is
/// picked goes to `node`.
public struct FilesToPick: Identifiable, Equatable, Sendable {
    public let id: Int
    public let node: String
    /// Extensions with their dot (`.ldt`) or media types.
    public let accept: [String]
    public let multiple: Bool

    /// The types the system's dialog offers (any file when none is known).
    public var types: [UTType] {
        let known = accept.compactMap { a -> UTType? in
            a.hasPrefix(".") ? UTType(filenameExtension: String(a.dropFirst())) : UTType(mimeType: a)
        }
        return known.isEmpty ? [.data] : known
    }
}

/// A file's bytes as the system's dialogs take them.
struct ExportedFile: FileDocument {
    static let readableContentTypes: [UTType] = [.data]
    let data: Data

    init(_ data: Data) { self.data = data }

    init(configuration: ReadConfiguration) throws {
        data = configuration.file.regularFileContents ?? Data()
    }

    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper {
        FileWrapper(regularFileWithContents: data)
    }
}

extension ScreenStore {
    /// The system's clipboard.
    public nonisolated static func copyToPasteboard(_ text: String) {
        #if canImport(AppKit)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        #elseif canImport(UIKit)
        UIPasteboard.general.string = text
        #endif
    }

    /// The system's browser (or the app a link belongs to).
    @MainActor public static func openInSystem(_ url: URL) {
        #if canImport(AppKit)
        NSWorkspace.shared.open(url)
        #elseif canImport(UIKit)
        UIApplication.shared.open(url)
        #endif
    }
}

extension View {
    /// The screen's passing messages over this view, at its foot. Put it on
    /// what fills the window (a `ScreenView` is often inside a scroll view,
    /// where its own foot is out of sight).
    public func toasts(of store: ScreenStore) -> some View {
        overlay(alignment: .bottom) { ToastStack(store: store) }
    }

    /// The same for a screen that may not be there (the top panel).
    public func toasts(of store: ScreenStore?) -> some View {
        overlay(alignment: .bottom) {
            if let store { ToastStack(store: store) }
        }
    }
}

/// The file dialogs a screen's effects ask for, around its view.
struct ShellServices: ViewModifier {
    let store: ScreenStore

    func body(content: Content) -> some View {
        @Bindable var store = store
        content
            .fileImporter(
                isPresented: Binding(get: { store.picking != nil }, set: { if !$0 { store.picking = nil } }),
                allowedContentTypes: store.picking?.types ?? [.data],
                allowsMultipleSelection: store.picking?.multiple ?? false
            ) { result in
                let node = store.picking?.node
                store.picking = nil
                guard let node, case .success(let urls) = result else { return }
                for url in urls { store.picked(node, url: url) }
            }
            .fileExporter(
                isPresented: Binding(get: { store.exporting != nil }, set: { if !$0 { store.exporting = nil } }),
                document: store.exporting.map { ExportedFile($0.data) },
                contentType: store.exporting.flatMap { UTType(mimeType: $0.mime) } ?? .data,
                defaultFilename: store.exporting?.name
            ) { _ in store.exporting = nil }
    }
}

struct ToastStack: View {
    let store: ScreenStore

    var body: some View {
        let toasts = store.toasts
        VStack(spacing: 6) {
            ForEach(toasts) { toast in
                Text(toast.text)
                    .font(.callout)
                    .foregroundStyle(toast.tone.color ?? .primary)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 8)
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 9))
                    .overlay(RoundedRectangle(cornerRadius: 9).stroke(Color.primary.opacity(0.15), lineWidth: 0.5))
                    .shadow(radius: 6, y: 2)
                    .accessibilityAddTraits(.isStaticText)
                    .transition(.opacity)
            }
        }
        .padding(.bottom, 18)
        .allowsHitTesting(false)
        .animation(.easeOut(duration: 0.18), value: toasts)
    }
}
