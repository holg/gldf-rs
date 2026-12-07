// A running screen as SwiftUI sees it: one observable box per node, so a
// reply from the session redraws only the views of the nodes it names.
import GldfAppKit
import CoreGraphics
import Foundation
import ImageIO
import Observation
import UniformTypeIdentifiers

/// One node. Its view observes this box, nothing else.
@Observable
public final class NodeBox: Identifiable {
    public var node: UINode
    public var id: String { node.id }
    init(_ node: UINode) { self.node = node }
}

/// How long events take: sent to applied (the round trip a slider's
/// drag feels), for the spike's read-out and the device measurements.
public struct ScreenTimings: Sendable {
    public var events = 0
    /// Events that never went: a newer one of their kind took their place.
    public var replaced = 0
    public var totalMs = 0.0
    public var worstMs = 0.0
    public var replyBytes = 0
    public var meanMs: Double { events == 0 ? 0 : totalMs / Double(events) }
    public var meanBytes: Int { events == 0 ? 0 : replyBytes / events }
}

/// Tells the store when the screen changed by itself (called on a Rust
/// thread): the changes are fetched on the store's queue and applied on
/// the main thread.
private final class Observer: SessionObserver, @unchecked Sendable {
    let session: ScreenSession
    let queue: DispatchQueue
    weak var store: ScreenStore?

    init(session: ScreenSession, queue: DispatchQueue) {
        self.session = session
        self.queue = queue
    }

    func changed() {
        queue.async { [self] in
            let reply = session.takeChanges()
            DispatchQueue.main.async { [weak store] in
                if let decoded = UIReply.decode(reply) { store?.apply(decoded) }
            }
        }
    }
}

/// An event that waits for its turn and may be replaced by a newer one of
/// its kind meanwhile (a handle's position while it is dragged).
private final class Slot: @unchecked Sendable {
    private let lock = NSLock()
    private var json: String?

    init(_ json: String) { self.json = json }

    /// False when the event has gone to the screen already.
    func replace(_ newer: String) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        guard json != nil else { return false }
        json = newer
        return true
    }

    func take() -> String? {
        lock.lock()
        defer { lock.unlock() }
        let taken = json
        json = nil
        return taken
    }
}

/// The screen: its nodes, the way to send events, its pictures.
@MainActor
@Observable
public final class ScreenStore {
    public let session: ScreenSession
    @ObservationIgnored private var boxes: [String: NodeBox] = [:]
    /// Changes when a node comes or goes (a view that looks one up by id
    /// and found none reads this, so it draws once the node is there).
    public private(set) var generation = 0
    public private(set) var rootId = "root"
    /// The highest event the screen has seen.
    public private(set) var ack: UInt64 = 0
    public private(set) var rev: UInt64 = 0
    /// What the screen asks its shell to do.
    @ObservationIgnored public var onEffect: ((ShellEffect) -> Void)?
    /// After an event's reply was applied (a host that draws on demand
    /// starts drawing again).
    @ObservationIgnored public var onReply: (() -> Void)?
    @ObservationIgnored public private(set) var timings = ScreenTimings()

    @ObservationIgnored private var seq: UInt64 = 0
    /// Events go to the session in order, off the main thread.
    @ObservationIgnored private let queue = DispatchQueue(label: "eu.trahe.gldf-app.screen", qos: .userInteractive)
    @ObservationIgnored private let observer: Observer
    /// Events that wait and may still be replaced, by their key.
    @ObservationIgnored private var slots: [String: Slot] = [:]
    @ObservationIgnored private var images: [ImageKey: CGImage] = [:]
    @ObservationIgnored private var imagesWanted: Set<ImageKey> = []
    /// Picture files (PNG, JPEG) decoded, by resource.
    @ObservationIgnored private var pictures: [ResRef: CGImage] = [:]
    @ObservationIgnored private var picturesWanted: Set<ResRef> = []
    /// Resources known to be SVG (made into pixels at the size shown).
    @ObservationIgnored private var drawings: Set<ResRef> = []
    /// Pictures fetched from the net, by their address (nil: it failed).
    @ObservationIgnored private var fetched: [URL: CGImage?] = [:]
    @ObservationIgnored private var fetching: Set<URL> = []
    /// Files the user picked, by the token the screen knows them by.
    @ObservationIgnored private var files: [String: URL] = [:]
    /// Where the app's own files lie (what a screen fetches without a
    /// scheme: `ocr/det.onnx`), in the order they are looked in.
    @ObservationIgnored public var assetFolders: [URL] = ScreenStore.defaultAssetFolders
    /// Where the small values screens keep between runs are written.
    @ObservationIgnored public var kept = KeptValues()
    /// Puts text on the clipboard (the system's, unless a test says else).
    @ObservationIgnored public var copyText: (String) -> Void = ScreenStore.copyToPasteboard
    /// Opens a page (the system's browser, unless a test says else).
    @ObservationIgnored public var openURL: (URL) -> Void = { ScreenStore.openInSystem($0) }
    /// Passing messages that show now.
    public private(set) var toasts: [Toast] = []
    /// How long a passing message shows (s).
    @ObservationIgnored public var toastSeconds = 4.0
    /// A file the screen wants saved or shared: `ScreenView` shows the dialog.
    public var exporting: FileToExport?
    /// Files the screen asks the user for: `ScreenView` shows the dialog.
    public var picking: FilesToPick?
    /// A shell's own question in this screen's file dialog (a tool the
    /// shell draws, such as the TM-25 viewer, reading a file by its path):
    /// the next picked file goes there instead of to the screen.
    @ObservationIgnored public var pickedHere: ((URL) -> Void)?
    @ObservationIgnored private var asked = 0
    /// Counts pictures made (views waiting for one read it).
    public private(set) var imageGeneration = 0
    /// Map tiles a picture names by address (the Outdoor designer's site
    /// map) come after it was drawn: when some came, pictures are drawn
    /// again.
    @ObservationIgnored private var remoteSeen: UInt64 = 0
    @ObservationIgnored private var remoteTimer: Timer?

    public init(session: ScreenSession) {
        self.session = session
        observer = Observer(session: session, queue: queue)
        if let reply = UIReply.decode(session.snapshot()) {
            apply(reply)
        }
        observer.store = self
        session.setObserver(observer: observer)
        remoteSeen = remoteGeneration()
        remoteTimer = Timer.scheduledTimer(withTimeInterval: 0.5, repeats: true) { [weak self] _ in
            Task { @MainActor in self?.checkRemote() }
        }
    }

    /// Stop listening to the session (when the screen goes away).
    public func close() {
        session.setObserver(observer: nil)
        remoteTimer?.invalidate()
        remoteTimer = nil
    }

    /// Tiles came: the pictures are made again (with them).
    private func checkRemote() {
        let now = remoteGeneration()
        guard now != remoteSeen else { return }
        remoteSeen = now
        images.removeAll()
        imageGeneration += 1
    }

    public func box(_ id: String) -> NodeBox? { boxes[id] }
    public func node(_ id: String) -> UINode? { boxes[id]?.node }
    public var nodeCount: Int { boxes.count }
    /// The kinds this screen uses that the renderer does not know.
    public var unknownKinds: [String] {
        Array(Set(boxes.values.filter { $0.node.kind == .unknown }.map(\.node.kindName))).sorted()
    }

    // MARK: events

    private func nextSeq() -> UInt64 {
        seq += 1
        return seq
    }

    /// Send an event (built with the next sequence number).
    public func send(_ event: (UInt64) -> String) {
        // what comes after this event must not overtake it
        slots.removeAll()
        let json = event(nextSeq())
        let sent = CFAbsoluteTimeGetCurrent()
        queue.async { [weak self, session] in
            let reply = try? session.dispatch(event: json)
            DispatchQueue.main.async { self?.applied(reply, sent: sent) }
        }
    }

    /// Send an event of which only the newest matters (a handle's place
    /// while it is dragged): while one of the same `key` still waits for
    /// the screen, the new one takes its place. The screen then follows
    /// the pointer as fast as it can, and never falls behind it.
    public func sendLatest(_ key: String, _ event: (UInt64) -> String) {
        let json = event(nextSeq())
        if let waiting = slots[key], waiting.replace(json) {
            timings.replaced += 1
            return
        }
        let slot = Slot(json)
        slots[key] = slot
        let sent = CFAbsoluteTimeGetCurrent()
        queue.async { [weak self, session] in
            guard let json = slot.take() else { return }
            let reply = try? session.dispatch(event: json)
            DispatchQueue.main.async {
                guard let self else { return }
                if self.slots[key] === slot { self.slots[key] = nil }
                self.applied(reply, sent: sent)
            }
        }
    }

    private func applied(_ reply: String?, sent: CFAbsoluteTime) {
        guard let reply, let decoded = UIReply.decode(reply) else { return }
        apply(decoded)
        let ms = (CFAbsoluteTimeGetCurrent() - sent) * 1000
        timings.events += 1
        timings.totalMs += ms
        timings.worstMs = max(timings.worstMs, ms)
        timings.replyBytes += reply.utf8.count
        onReply?()
    }

    /// Something from the shell for the screen itself (a `data` event to
    /// its root): the place the globe picked, the answer to an effect.
    public func tell(_ name: String, _ data: JSON) {
        send { seq in
            UIEvent.json(["seq": seq, "node": "root", "e": "data", "name": name, "data": data.foundation])
        }
    }

    /// An event as the protocol writes it (`{"node": …, "e": …}`), sent
    /// with the next sequence number (scripted runs).
    public func send(json text: String) {
        guard let fields = (try? JSONSerialization.jsonObject(with: Data(text.utf8))) as? [String: Any]
        else { return }
        send { seq in
            var event = fields
            event["seq"] = seq
            return UIEvent.json(event)
        }
    }

    /// The screen's enabled file pickers, by id (scripted runs).
    public var filePickers: [String] {
        boxes.values.filter { $0.node.kind == .filePick && $0.node.enabled }.map(\.node.id).sorted()
    }

    public func change(_ node: String, _ value: Any, live: Bool = false) {
        send { UIEvent.change(seq: $0, node: node, value: value, live: live) }
    }

    public func press(_ node: String, item: String = "") {
        send { UIEvent.press(seq: $0, node: node, item: item) }
    }

    public func resetTimings() { timings = ScreenTimings() }


    /// Another language or appearance.
    public func setEnv(_ env: ScreenEnv) {
        if let reply = try? session.setEnv(env: env.json), let decoded = UIReply.decode(reply) {
            apply(decoded)
        }
    }

    func apply(_ reply: UIReply) {
        let patch = reply.patch
        rootId = patch.root
        ack = max(ack, patch.ack)
        rev = max(rev, patch.rev)
        var cameOrWent = false
        // new nodes first: a parent that lists them finds them
        for node in patch.changed where boxes[node.id] == nil {
            boxes[node.id] = NodeBox(node)
            cameOrWent = true
        }
        for node in patch.changed {
            if let box = boxes[node.id], box.node != node { box.node = node }
        }
        for id in patch.removed where boxes.removeValue(forKey: id) != nil {
            cameOrWent = true
        }
        if cameOrWent { generation += 1 }
        for effect in reply.effects where !answer(effect) { onEffect?(effect) }
    }

    // MARK: files

    /// A file the user picked: the screen is told its name and size and a
    /// token; its bytes go to the screen when it asks for them
    /// (`read_file`).
    public func picked(_ node: String, url: URL) {
        if let take = pickedHere {
            pickedHere = nil
            take(url)
            return
        }
        let token = url.absoluteString
        files[token] = url
        let size = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
        send {
            UIEvent.json(["seq": $0, "node": node, "e": "file", "token": token, "name": url.lastPathComponent, "size": size])
        }
    }

    /// Bytes for the screen (the answer to `read_file` is named
    /// `file:<token>`, the answer to `fetch` by its id; empty when they
    /// could not be had).
    public func give(_ name: String, _ bytes: Data) {
        queue.async { [weak self, session] in
            let reply = session.give(name: name, bytes: bytes)
            DispatchQueue.main.async {
                if let decoded = UIReply.decode(reply) { self?.apply(decoded) }
                self?.onReply?()
            }
        }
    }

    /// The folders the app's own files are looked for in: those named by
    /// `GLDF_APP_ASSETS` (divided by ":"), then the app's resources.
    public nonisolated static var defaultAssetFolders: [URL] {
        var folders: [URL] = []
        if let named = ProcessInfo.processInfo.environment["GLDF_APP_ASSETS"] {
            folders += named.split(separator: ":").map { URL(fileURLWithPath: String($0)) }
        }
        if let resources = Bundle.main.resourceURL {
            folders += [resources, resources.appendingPathComponent("assets")]
        }
        return folders
    }

    /// One of the app's own files from the first folder that has it. A
    /// path that leaves the folders is none.
    nonisolated static func asset(_ path: String, in folders: [URL]) -> Data? {
        let parts = path.split(separator: "/", omittingEmptySubsequences: false)
        guard !path.hasPrefix("/"), !parts.contains(where: { $0.isEmpty || $0 == "." || $0 == ".." }) else { return nil }
        for folder in folders {
            if let data = try? Data(contentsOf: folder.appendingPathComponent(path), options: .mappedIfSafe) { return data }
        }
        return nil
    }

    /// True when a screen with this `accept` takes a file of this name
    /// (extensions with their dot, media types, families such as `image/*`;
    /// nothing = no files). The rule of `ScreenProps::takes` in Rust.
    public nonisolated static func takes(_ accept: [String], name: String) -> Bool {
        let name = name.lowercased()
        let type = UTType(filenameExtension: (name as NSString).pathExtension)
        return accept.contains { wanted in
            let a = wanted.lowercased()
            if a.hasSuffix("/*") {
                let family = String(a.dropLast(2))
                return type?.preferredMIMEType?.hasPrefix(family + "/") == true
            }
            if a.hasPrefix(".") { return name.hasSuffix(a) }
            return type?.preferredMIMEType == a
        }
    }

    /// What every shell does the same way: a picked file read, a file
    /// fetched. False when the effect is the shell's own.
    private func answer(_ effect: ShellEffect) -> Bool {
        switch effect.fx {
        case "read_file":
            let token = effect.fields.string("token")
            let url = files[token] ?? URL(string: token) ?? URL(fileURLWithPath: token)
            DispatchQueue.global(qos: .userInitiated).async { [weak self] in
                // (a file from the system's picker is the app's only inside this pair)
                let scoped = url.startAccessingSecurityScopedResource()
                let bytes = (try? Data(contentsOf: url)) ?? Data()
                if scoped { url.stopAccessingSecurityScopedResource() }
                DispatchQueue.main.async { self?.give("file:\(token)", bytes) }
            }
            return true
        case "fetch":
            let id = effect.fields.string("id")
            let address = effect.fields.string("url")
            if !address.contains("://") {
                // one of the app's own files
                let folders = assetFolders
                DispatchQueue.global(qos: .userInitiated).async { [weak self] in
                    let bytes = Self.asset(address, in: folders) ?? Data()
                    DispatchQueue.main.async { self?.give(id, bytes) }
                }
                return true
            }
            guard let url = URL(string: address) else {
                give(id, Data())
                return true
            }
            URLSession.shared.dataTask(with: url) { [weak self] data, response, _ in
                let ok = (response as? HTTPURLResponse).map { (200..<300).contains($0.statusCode) } ?? (data != nil)
                let bytes = ok ? (data ?? Data()) : Data()
                DispatchQueue.main.async { self?.give(id, bytes) }
            }.resume()
            return true
        case "copy_text":
            copyText(effect.fields.string("text"))
            return true
        case "open_url":
            if let url = URL(string: effect.fields.string("url")) { openURL(url) }
            return true
        case "store":
            kept.set(effect.fields.string("key"), effect.fields["value"].string)
            return true
        case "toast":
            asked += 1
            let toast = Toast(id: asked, text: effect.fields.string("text"), tone: Tone(rawValue: effect.fields.string("tone")) ?? .normal)
            toasts.append(toast)
            DispatchQueue.main.asyncAfter(deadline: .now() + toastSeconds) { [weak self] in
                self?.toasts.removeAll { $0.id == toast.id }
            }
            return true
        case "save_file", "share":
            // the resource is fetched beside the UI; the view shows the dialog
            let name = effect.fields.string("name")
            let mime = effect.fields.string("mime")
            let share = effect.fx == "share"
            let resource = effect.fields.string("resource")
            let session = self.session
            DispatchQueue.global(qos: .userInitiated).async { [weak self] in
                guard let found = session.resource(id: resource) else { return }
                // (a picture drawn as SVG and wanted as a PNG is drawn, twice its size)
                let drawn = mime == "image/png" && found.mime == "image/svg+xml"
                    ? try? session.picturePng(id: resource, scale: 2) : nil
                let data = drawn ?? (found.bytes.isEmpty ? Data(found.text.utf8) : found.bytes)
                DispatchQueue.main.async {
                    guard let self else { return }
                    self.asked += 1
                    self.exporting = FileToExport(id: self.asked, name: name, mime: mime, data: data, share: share)
                }
            }
            return true
        case "open_file":
            asked += 1
            picking = FilesToPick(
                id: asked, node: effect.fields.string("node"), accept: effect.fields.strings("accept"),
                multiple: effect.fields.bool("multiple"))
            return true
        default:
            return false
        }
    }

    // MARK: pictures

    struct ImageKey: Hashable {
        let res: ResRef
        let width: Int
        let height: Int
        let ink: String
    }

    /// An SVG resource as a picture of `width` × `height` pixels, drawn in
    /// `ink`. Nil until it is made (the view reads `imageGeneration` and is
    /// drawn again then).
    public func image(_ res: ResRef, width: Int, height: Int, ink: String) -> CGImage? {
        let key = ImageKey(res: res, width: width, height: height, ink: ink)
        if let made = images[key] { return made }
        guard width > 0, height > 0, !imagesWanted.contains(key) else { return nil }
        imagesWanted.insert(key)
        let session = self.session
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let picture = try? session.rasterize(id: res.id, width: UInt32(width), height: UInt32(height), ink: ink)
            let made = picture.flatMap(Self.cgImage)
            DispatchQueue.main.async {
                guard let self else { return }
                self.imagesWanted.remove(key)
                guard let made else { return }
                // older revisions of the same resource go
                self.images = self.images.filter { $0.key.res.id != res.id || $0.key.res.rev == res.rev }
                self.images[key] = made
                self.imageGeneration += 1
            }
        }
        return nil
    }

    /// A picture resource (a PNG or JPEG file, or plain pixels) decoded.
    /// Nil until it is made (the view reads `imageGeneration`).
    public func picture(_ res: ResRef) -> CGImage? {
        if let made = pictures[res] { return made }
        guard !picturesWanted.contains(res) else { return nil }
        picturesWanted.insert(res)
        let session = self.session
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let made = session.resource(id: res.id).flatMap(Self.decoded)
            DispatchQueue.main.async {
                guard let self else { return }
                self.picturesWanted.remove(res)
                guard let made else { return }
                self.pictures = self.pictures.filter { $0.key.id != res.id }
                self.pictures[res] = made
                self.imageGeneration += 1
            }
        }
        return nil
    }

    /// A picture of a graphic's overlay, whatever its resource is: a picture
    /// file as it is, an SVG at `width` × `height` pixels in `ink`. Nil
    /// until it is made.
    public func overlayPicture(_ res: ResRef, width: Int, height: Int, ink: String) -> CGImage? {
        if let made = pictures[res] { return made }
        if drawings.contains(res) { return image(res, width: width, height: height, ink: ink) }
        guard !picturesWanted.contains(res) else { return nil }
        picturesWanted.insert(res)
        let session = self.session
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let data = session.resource(id: res.id)
            let drawing = data?.mime == "image/svg+xml"
            let made = drawing ? nil : data.flatMap(Self.decoded)
            DispatchQueue.main.async {
                guard let self else { return }
                self.picturesWanted.remove(res)
                if drawing {
                    self.drawings = self.drawings.filter { $0.id != res.id }
                    self.drawings.insert(res)
                } else if let made {
                    self.pictures = self.pictures.filter { $0.key.id != res.id }
                    self.pictures[res] = made
                } else {
                    return
                }
                self.imageGeneration += 1
            }
        }
        return nil
    }

    /// A picture from the net (a map tile). Nil until it is there, and when
    /// it could not be had.
    public func fetchedPicture(_ url: URL) -> CGImage? {
        if let known = fetched[url] { return known }
        guard !fetching.contains(url) else { return nil }
        fetching.insert(url)
        URLSession.shared.dataTask(with: url) { [weak self] data, _, _ in
            let made = data.flatMap { CGImageSourceCreateWithData($0 as CFData, nil) }.flatMap { CGImageSourceCreateImageAtIndex($0, 0, nil) }
            DispatchQueue.main.async {
                guard let self else { return }
                self.fetching.remove(url)
                self.fetched[url] = .some(made)
                if made != nil { self.imageGeneration += 1 }
            }
        }.resume()
        return nil
    }

    nonisolated static func decoded(_ data: ResourceData) -> CGImage? {
        if data.mime == "image/x-rgba" {
            return cgImage(RgbaImage(width: data.width, height: data.height, pixels: data.bytes), straight: true)
        }
        guard let source = CGImageSourceCreateWithData(data.bytes as CFData, nil) else { return nil }
        return CGImageSourceCreateImageAtIndex(source, 0, nil)
    }

    nonisolated static func cgImage(_ picture: RgbaImage) -> CGImage? {
        cgImage(picture, straight: false)
    }

    /// `straight`: the colours are not multiplied by their alpha.
    nonisolated static func cgImage(_ picture: RgbaImage, straight: Bool) -> CGImage? {
        guard let provider = CGDataProvider(data: Data(picture.pixels) as CFData) else { return nil }
        return CGImage(
            width: Int(picture.width), height: Int(picture.height), bitsPerComponent: 8, bitsPerPixel: 32,
            bytesPerRow: Int(picture.width) * 4, space: CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGBitmapInfo(rawValue: (straight ? CGImageAlphaInfo.last : CGImageAlphaInfo.premultipliedLast).rawValue),
            provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    }
}

/// Where a screen runs, as the shell says it.
public struct ScreenEnv: Sendable {
    public var lang: String
    public var dark: Bool
    public var compact: Bool
    public var decimalComma = false
    public var caps: [String] = []
    /// The small values the app kept between runs (`KeptValues.all`), as
    /// the screen that opens gets them.
    public var stored: [String: String] = [:]

    public init(lang: String, dark: Bool, compact: Bool, caps: [String] = [], stored: [String: String] = [:]) {
        self.lang = lang
        self.dark = dark
        self.compact = compact
        self.caps = caps
        self.stored = stored
    }

    /// The app's language as the core names it ("pt-BR", "zh", "de" …).
    public static var systemLanguage: String {
        let code = Locale.preferredLanguages.first ?? "en"
        if code.hasPrefix("pt") { return "pt-BR" }
        return String(code.prefix(2))
    }

    public var json: String {
        let day = DateFormatter()
        day.calendar = Calendar(identifier: .gregorian)
        day.locale = Locale(identifier: "en_US_POSIX")
        day.dateFormat = "yyyy-MM-dd"
        return UIEvent.json([
            "lang": lang, "dark": dark, "compact": compact, "decimal_comma": decimalComma,
            "today": day.string(from: Date()), "caps": caps, "stored": stored,
        ])
    }
}
