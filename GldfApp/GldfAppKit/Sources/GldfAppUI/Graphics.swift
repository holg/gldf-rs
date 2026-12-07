// The `graphic` node: a base picture, what is drawn over it, handles to
// drag and a camera. The base is the screen's SVG made into pixels by the
// Rust side; the overlay is drawn here, in the graphic's own world, so a
// handle follows the finger at once and the screen follows the handle.
import GldfAppKit
import SwiftUI

/// One drawing instruction of a graphic's overlay.
enum DrawOp {
    case path(points: [CGPoint], closed: Bool, stroke: String, fill: String, width: Double, widthInPx: Bool, dash: [Double])
    case circle(at: CGPoint, r: Double, rInPx: Bool, stroke: String, fill: String)
    case text(at: CGPoint, text: String, size: Double, align: String, color: String)
    case handle(id: String, at: CGPoint, r: Double, label: String, color: String, draggable: Bool, active: Bool)
    /// A picture over the base (a map tile, a plan's scan): one of the
    /// screen's resources, or fetched from a URL.
    case image(rect: CGRect, resource: ResRef?, url: String, opacity: Double)

    init?(_ j: JSON) {
        func point(_ j: JSON) -> CGPoint {
            let a = j.array.compactMap(\.double)
            return a.count == 2 ? CGPoint(x: a[0], y: a[1]) : .zero
        }
        switch j.string("op") {
        case "path":
            self = .path(
                points: j["points"].array.map(point), closed: j.bool("closed"), stroke: j.string("stroke"),
                fill: j.string("fill"), width: j.double("width") ?? 0, widthInPx: j.string("width_in") == "px",
                dash: j["dash"].array.compactMap(\.double))
        case "circle":
            self = .circle(
                at: point(j["at"]), r: j.double("r") ?? 0, rInPx: j.string("r_in") == "px",
                stroke: j.string("stroke"), fill: j.string("fill"))
        case "text":
            self = .text(
                at: point(j["at"]), text: j.string("text"), size: j.double("size") ?? 0,
                align: j.string("align"), color: j.string("color"))
        case "handle":
            self = .handle(
                id: j.string("id"), at: point(j["at"]), r: j.double("r") ?? 0, label: j.string("label"),
                color: j.string("color"), draggable: j.bool("draggable", default: true), active: j.bool("active"))
        case "image":
            let r = j["rect"].array.compactMap(\.double)
            guard r.count == 4 else { return nil }
            self = .image(
                rect: CGRect(x: r[0], y: r[1], width: r[2], height: r[3]), resource: ResRef(j["resource"]),
                url: j.string("url"), opacity: j.double("opacity") ?? 1)
        default:
            return nil
        }
    }
}

/// A colour as the protocol writes it: `#rrggbb` or `#rrggbbaa`.
func protocolColor(_ text: String) -> Color? {
    guard text.hasPrefix("#") else { return nil }
    let hex = text.dropFirst()
    guard hex.count == 6 || hex.count == 8, let value = UInt64(hex, radix: 16) else { return nil }
    let rgba = hex.count == 6 ? (value << 8) | 0xff : value
    return Color(
        .sRGB, red: Double((rgba >> 24) & 0xff) / 255, green: Double((rgba >> 16) & 0xff) / 255,
        blue: Double((rgba >> 8) & 0xff) / 255, opacity: Double(rgba & 0xff) / 255)
}

/// What a graphic node says, read once per drawing.
struct GraphicModel {
    let world: CGRect
    let ops: [DrawOp]
    /// "none", "zoom" or "pan_zoom".
    let camera: String
    /// "none", "tap", "drag" or "all".
    let claims: String
    let height: Double
    /// The page's main picture (the plain wheel zooms it): as large as the
    /// window lets it be.
    let wheel: Bool
    let base: ResRef?
    /// "svg" (made into pixels by the core) or "image" (a picture file).
    let baseKind: String

    init(_ node: UINode) {
        let w = node.p["world"].array.compactMap(\.double)
        world = w.count == 4 && w[2] > 0 && w[3] > 0 ? CGRect(x: w[0], y: w[1], width: w[2], height: w[3]) : CGRect(x: 0, y: 0, width: 1, height: 1)
        ops = node.p["overlay"].array.compactMap(DrawOp.init)
        camera = node.p["camera"].string ?? "none"
        claims = node.p["claims"].string ?? "none"
        height = node.p.double("height") ?? 0
        wheel = node.p.bool("wheel")
        base = ResRef(node.p["base"])
        baseKind = node.p["base_kind"].string ?? "svg"
    }

    var hasCamera: Bool { camera != "none" }
    var takesTaps: Bool { claims == "tap" || claims == "all" }
    var takesDrags: Bool { claims == "drag" || claims == "all" }
    var hasHandles: Bool {
        ops.contains { if case .handle = $0 { return true } else { return false } }
    }
    var interactive: Bool { hasCamera || claims != "none" || hasHandles }
}

/// From the graphic's world to the view and back, through the camera.
struct WorldFrame {
    let view: CGRect
    let size: CGSize

    var scale: CGFloat { size.width / view.width }

    func point(_ p: CGPoint) -> CGPoint {
        CGPoint(x: (p.x - view.minX) / view.width * size.width, y: (p.y - view.minY) / view.height * size.height)
    }

    func world(_ p: CGPoint) -> CGPoint {
        CGPoint(x: view.minX + p.x / size.width * view.width, y: view.minY + p.y / size.height * view.height)
    }
}

/// The camera's rectangle kept inside the world (the world's shape, never
/// larger); nil when it shows all.
func cameraView(_ wanted: CGRect?, in world: CGRect) -> CGRect {
    guard let wanted, wanted.width > 0, wanted.width < world.width * 0.999 else { return world }
    let w = min(wanted.width, world.width)
    let h = w * world.height / world.width
    return CGRect(
        x: min(max(wanted.minX, world.minX), world.maxX - w),
        y: min(max(wanted.minY, world.minY), world.maxY - h),
        width: w, height: h)
}

/// How far in the camera goes (times the whole world).
private let maxZoom: CGFloat = 24

/// The view `factor` times as wide (below 1: closer); the world point at
/// `anchor` (0–1 of the view) stays where it is.
func zoomedView(_ view: CGRect, in world: CGRect, anchor: UnitPoint, factor: CGFloat) -> CGRect? {
    let w = min(max(view.width * factor, world.width / maxZoom), world.width)
    if w >= world.width * 0.999 { return nil }
    let h = w * world.height / world.width
    let px = view.minX + anchor.x * view.width
    let py = view.minY + anchor.y * view.height
    return cameraView(CGRect(x: px - anchor.x * w, y: py - anchor.y * h, width: w, height: h), in: world)
}

struct GraphicNode: View {
    let node: UINode
    @Environment(ScreenStore.self) private var store
    @Environment(\.displayScale) private var scale
    @Environment(\.colorScheme) private var scheme

    /// The part of the world that is shown (nil: all of it).
    @State private var camera: CGRect?
    /// The pointer is on the picture (macOS).
    @State private var pointerOn = false
    /// The picture fills the window (⤢).
    @State private var full = false
    /// This view is the full-window one (its ⤢ closes it).
    var inFullWindow = false
    @Environment(\.dismiss) private var dismiss
    /// The handle the user holds and where they have it (world).
    @State private var held: (id: String, at: CGPoint)?
    /// What the drag in progress is.
    @State private var drag: Drag?
    /// The camera when a pinch began.
    @State private var pinchFrom: CGRect?

    private enum Drag {
        /// A handle: from the pointer to its centre (world), so it does not
        /// jump under the finger.
        case handle(id: String, grip: CGSize, draggable: Bool)
        /// Empty space: the camera then (a pan), or a drag the screen takes.
        case empty(camera: CGRect, drawing: Bool)
    }

    /// How near a handle a press must be (points): a finger gets more room.
    private func reach(_ r: Double) -> CGFloat {
        #if os(iOS)
        return max(r + 6, 22)
        #else
        return max(r + 6, 10)
        #endif
    }

    var body: some View {
        let model = GraphicModel(node)
        let limit = model.height
        GeometryReader { geo in
            let frame = WorldFrame(view: cameraView(camera, in: model.world), size: geo.size)
            // the overlay's pictures are asked for here (they are made
            // beside the UI; the view draws again when one is there)
            let pictures = overlayPictures(model, frame)
            ZStack(alignment: .topLeading) {
                basePicture(model, frame)
                Canvas { context, _ in
                    draw(model, frame, pictures, &context)
                }
                .allowsHitTesting(false)
            }
            .frame(width: geo.size.width, height: geo.size.height)
            .clipped()
            .contentShape(Rectangle())
            .modifier(Pointer(on: model.interactive && node.enabled, drag: dragGesture(model, geo.size), pinch: pinchGesture(model), double: doubleTap(model, geo.size)))
        }
        // (on the picture itself, not on the room left beside it; where
        // there is a pointer, only while it is on the picture or the picture
        // is zoomed: they hide nothing of a picture one only looks at)
        .overlay(alignment: .topTrailing) {
            if model.hasCamera && node.enabled {
                zoomButtons(model).opacity(toolsShown(model) ? 1 : 0)
            }
        }
        #if os(macOS)
        .onHover { pointerOn = $0 }
        #endif
        .aspectRatio(model.world.width / model.world.height, contentMode: .fit)
        .modifier(PictureSize(wheel: model.wheel && !inFullWindow, limit: limit))
        .accessibilityLabel(node.p.string("alt"))
        #if os(iOS)
        .fullScreenCover(isPresented: $full) { FullWindowGraphic(node: node, store: store) }
        #else
        .sheet(isPresented: $full) { FullWindowGraphic(node: node, store: store) }
        #endif
    }

    // MARK: drawing

    /// The base picture under the camera: made at the pixels it is shown
    /// in (twice or four times as fine when the camera is close), in the
    /// theme's ink.
    @ViewBuilder
    private func basePicture(_ model: GraphicModel, _ frame: WorldFrame) -> some View {
        let _ = store.imageGeneration
        let zoom = model.world.width / frame.view.width
        let fine: CGFloat = zoom > 2.5 ? 4 : (zoom > 1.25 ? 2 : 1)
        let ink = scheme == .dark ? "#9aa4b2" : "#5b6472"
        let pixels = { (k: CGFloat) in (Int(frame.size.width * scale * k), Int(frame.size.height * scale * k)) }
        if let base = model.base {
            // a picture file as it is; an SVG at the fineness shown (the fine
            // one when it is made, the plain one meanwhile)
            let file = model.baseKind == "image" ? store.picture(base) : nil
            let sharp = model.baseKind == "image" ? nil : store.image(base, width: pixels(fine).0, height: pixels(fine).1, ink: ink)
            let plain =
                model.baseKind != "image" && sharp == nil && fine > 1
                ? store.image(base, width: pixels(1).0, height: pixels(1).1, ink: ink) : nil
            if let picture = file ?? sharp ?? plain {
                let k = zoom
                Image(decorative: picture, scale: scale)
                    .resizable()
                    .interpolation(.high)
                    .frame(width: frame.size.width * k, height: frame.size.height * k)
                    .offset(
                        x: -(frame.view.minX - model.world.minX) / model.world.width * frame.size.width * k,
                        y: -(frame.view.minY - model.world.minY) / model.world.height * frame.size.height * k)
            }
        }
    }

    /// The pictures of the overlay's `image` ops that are made, by the
    /// op's place in the overlay.
    private func overlayPictures(_ model: GraphicModel, _ frame: WorldFrame) -> [Int: CGImage] {
        let _ = store.imageGeneration
        let ink = scheme == .dark ? "#9aa4b2" : "#5b6472"
        var found: [Int: CGImage] = [:]
        for (i, op) in model.ops.enumerated() {
            guard case let .image(rect, resource, url, _) = op else { continue }
            let pixels = (
                max(1, Int(rect.width * frame.scale * scale)), max(1, Int(rect.height * frame.scale * scale))
            )
            if let resource {
                found[i] = store.overlayPicture(resource, width: min(pixels.0, 4096), height: min(pixels.1, 4096), ink: ink)
            } else if let address = URL(string: url), !url.isEmpty {
                found[i] = store.fetchedPicture(address)
            }
        }
        return found
    }

    private func draw(_ model: GraphicModel, _ frame: WorldFrame, _ pictures: [Int: CGImage], _ context: inout GraphicsContext) {
        let ink = scheme == .dark ? Color(white: 0.9) : Color(white: 0.15)
        for (index, op) in model.ops.enumerated() {
            switch op {
            case let .path(points, closed, stroke, fill, width, widthInPx, dash):
                guard points.count > 1 else { continue }
                var path = Path()
                path.addLines(points.map(frame.point))
                if closed {
                    path.closeSubpath()
                    if let fill = protocolColor(fill) { context.fill(path, with: .color(fill)) }
                }
                if !stroke.isEmpty {
                    let k = widthInPx ? 1 : frame.scale
                    let line = max((width > 0 ? width : 1) * k, 0.5)
                    context.stroke(
                        path, with: .color(protocolColor(stroke) ?? ink),
                        style: StrokeStyle(lineWidth: line, lineJoin: .round, dash: dash.map { $0 * k }))
                }
            case let .circle(at, r, rInPx, stroke, fill):
                let radius = rInPx ? r : r * frame.scale
                let c = frame.point(at)
                let circle = Path(ellipseIn: CGRect(x: c.x - radius, y: c.y - radius, width: radius * 2, height: radius * 2))
                if let fill = protocolColor(fill) { context.fill(circle, with: .color(fill)) }
                if !stroke.isEmpty { context.stroke(circle, with: .color(protocolColor(stroke) ?? ink), lineWidth: 1) }
            case let .text(at, text, size, align, color):
                let anchor: UnitPoint = align == "center" ? .bottom : (align == "end" ? .bottomTrailing : .bottomLeading)
                context.draw(
                    Text(text).font(.system(size: size > 0 ? size : 11)).foregroundStyle(protocolColor(color) ?? ink),
                    at: frame.point(at), anchor: anchor)
            case let .handle(id, at, r, label, color, _, active):
                // the user's hand while they hold it, else the screen's place
                let mine = held?.id == id
                let c = frame.point(mine ? held!.at : at)
                let radius = r > 0 ? r : 8
                let circle = Path(ellipseIn: CGRect(x: c.x - radius, y: c.y - radius, width: radius * 2, height: radius * 2))
                context.fill(circle, with: .color(color.isEmpty ? Color.accentColor : (protocolColor(color) ?? Color.accentColor)))
                context.stroke(circle, with: .color(Color(.sRGB, red: 0.06, green: 0.09, blue: 0.16, opacity: 0.8)), lineWidth: 1)
                if mine || active {
                    let ring = Path(ellipseIn: CGRect(x: c.x - radius - 4, y: c.y - radius - 4, width: radius * 2 + 8, height: radius * 2 + 8))
                    context.stroke(ring, with: .color(Color(.sRGB, red: 0.96, green: 0.62, blue: 0.04)), lineWidth: 2)
                }
                if !label.isEmpty {
                    context.draw(Text(label).font(.system(size: radius * 1.1)).foregroundStyle(.white), at: c, anchor: .center)
                }
            case let .image(rect, _, _, opacity):
                guard let picture = pictures[index] else { continue }
                let a = frame.point(rect.origin)
                let b = frame.point(CGPoint(x: rect.maxX, y: rect.maxY))
                var layer = context
                if opacity > 0, opacity < 1 { layer.opacity = opacity }
                layer.draw(Image(decorative: picture, scale: 1), in: CGRect(x: a.x, y: a.y, width: b.x - a.x, height: b.y - a.y))
            }
        }
    }

    /// The zoom buttons are drawn (they are there to be pressed either way).
    private func toolsShown(_ model: GraphicModel) -> Bool {
        #if os(macOS)
        let view = cameraView(camera, in: model.world)
        return pointerOn || view.width < model.world.width * 0.999
        #else
        return true
        #endif
    }

    private func zoomButtons(_ model: GraphicModel) -> some View {
        let view = cameraView(camera, in: model.world)
        let close = view.width < model.world.width * 0.999
        let mark = { (name: String) in Image(systemName: name).frame(width: 22, height: 20).contentShape(Rectangle()) }
        // (on a plate of their own: the picture under them may be anything)
        return HStack(spacing: 2) {
            Button { setCamera(zoomedView(view, in: model.world, anchor: .center, factor: 1 / 1.5), model) } label: { mark("plus") }
                .accessibilityLabel("Zoom in")
            Button { setCamera(zoomedView(view, in: model.world, anchor: .center, factor: 1.5), model) } label: { mark("minus") }
                .disabled(!close)
                .accessibilityLabel("Zoom out")
            Button { setCamera(nil, model) } label: { mark("arrow.counterclockwise") }
                .disabled(!close)
                .accessibilityLabel("Show all")
            Button {
                if inFullWindow { dismiss() } else { full = true }
            } label: {
                mark(inFullWindow ? "arrow.down.right.and.arrow.up.left" : "arrow.up.left.and.arrow.down.right")
            }
            .accessibilityLabel(inFullWindow ? "Leave full window" : "Full window")
        }
        .buttonStyle(.plain)
        .font(.footnote.weight(.medium))
        .padding(3)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 7))
        .overlay(RoundedRectangle(cornerRadius: 7).stroke(Color.primary.opacity(0.15), lineWidth: 0.5))
        .padding(6)
    }

    // MARK: input

    private func setCamera(_ next: CGRect?, _ model: GraphicModel) {
        camera = next
        tellCamera(model)
    }

    /// The screen is told where the camera stands when it asked to be.
    private func tellCamera(_ model: GraphicModel) {
        guard model.camera == "pan_zoom" else { return }
        let view = cameraView(camera, in: model.world)
        let id = node.id
        store.send { UIEvent.camera(seq: $0, node: id, world: [view.minX, view.minY, view.width, view.height], pxPerUnit: 0) }
    }

    /// The handle a press at `location` (view points) means: the nearest
    /// within reach, the one drawn last when two are as near.
    private func handle(at location: CGPoint, _ model: GraphicModel, _ frame: WorldFrame) -> (id: String, at: CGPoint, draggable: Bool)? {
        var best: (d: CGFloat, id: String, at: CGPoint, draggable: Bool)?
        for op in model.ops {
            guard case let .handle(id, at, r, _, _, draggable, _) = op else { continue }
            let c = frame.point(at)
            let d = hypot(c.x - location.x, c.y - location.y)
            if d <= reach(r > 0 ? r : 8), best == nil || d <= best!.d {
                best = (d, id, at, draggable)
            }
        }
        return best.map { ($0.id, $0.at, $0.draggable) }
    }

    private func dragGesture(_ model: GraphicModel, _ size: CGSize) -> some Gesture {
        DragGesture(minimumDistance: 0, coordinateSpace: .local)
            .onChanged { value in
                let id = node.id
                let frame = WorldFrame(view: cameraView(camera, in: model.world), size: size)
                let moved = hypot(value.translation.width, value.translation.height) >= 4
                if drag == nil {
                    // what the press is on
                    let start = frame.world(value.startLocation)
                    if let hit = handle(at: value.startLocation, model, frame) {
                        drag = .handle(id: hit.id, grip: CGSize(width: hit.at.x - start.x, height: hit.at.y - start.y), draggable: hit.draggable)
                        if hit.draggable { held = (hit.id, hit.at) }
                        store.send { UIEvent.handle(seq: $0, node: id, handle: hit.id, phase: "down", x: hit.at.x, y: hit.at.y) }
                    } else {
                        drag = .empty(camera: frame.view, drawing: model.takesDrags)
                        if model.takesDrags {
                            store.send { UIEvent.pointer(seq: $0, node: id, phase: "down", x: start.x, y: start.y, pxPerUnit: frame.scale) }
                        }
                    }
                }
                guard moved, let drag else { return }
                switch drag {
                case let .handle(handle, grip, draggable):
                    guard draggable else { return }
                    let p = frame.world(value.location)
                    let at = CGPoint(x: p.x + grip.width, y: p.y + grip.height)
                    held = (handle, at)
                    // only the newest place matters while the screen works
                    store.sendLatest("\(id)/\(handle)") { UIEvent.handle(seq: $0, node: id, handle: handle, phase: "move", x: at.x, y: at.y) }
                case let .empty(from, drawing):
                    if drawing {
                        let p = frame.world(value.location)
                        store.sendLatest("\(id)/pointer") { UIEvent.pointer(seq: $0, node: id, phase: "move", x: p.x, y: p.y, pxPerUnit: frame.scale) }
                    } else if model.hasCamera, from.width < model.world.width * 0.999, pinchFrom == nil {
                        // the picture goes with the finger
                        let dx = value.translation.width / size.width * from.width
                        let dy = value.translation.height / size.height * from.height
                        camera = cameraView(from.offsetBy(dx: -dx, dy: -dy), in: model.world)
                    }
                }
            }
            .onEnded { value in
                let id = node.id
                let frame = WorldFrame(view: cameraView(camera, in: model.world), size: size)
                let moved = hypot(value.translation.width, value.translation.height) >= 4
                let p = frame.world(value.location)
                switch drag {
                case let .handle(handle, grip, draggable):
                    held = nil
                    if moved && draggable {
                        let at = CGPoint(x: p.x + grip.width, y: p.y + grip.height)
                        store.send { UIEvent.handle(seq: $0, node: id, handle: handle, phase: "up", x: at.x, y: at.y) }
                    } else {
                        store.send { UIEvent.handle(seq: $0, node: id, handle: handle, phase: "tap", x: p.x, y: p.y) }
                    }
                case let .empty(_, drawing):
                    if drawing {
                        store.send { UIEvent.pointer(seq: $0, node: id, phase: "up", x: p.x, y: p.y, pxPerUnit: frame.scale) }
                    } else if !moved, model.takesTaps {
                        store.send { UIEvent.pointer(seq: $0, node: id, phase: "tap", x: p.x, y: p.y, pxPerUnit: frame.scale) }
                    } else if moved {
                        tellCamera(model)
                    }
                case nil:
                    break
                }
                drag = nil
            }
    }

    private func pinchGesture(_ model: GraphicModel) -> some Gesture {
        MagnifyGesture()
            .onChanged { value in
                guard model.hasCamera else { return }
                if pinchFrom == nil { pinchFrom = cameraView(camera, in: model.world) }
                // a pinch is no drag of a handle
                if case .handle = drag { return }
                camera = zoomedView(pinchFrom!, in: model.world, anchor: value.startAnchor, factor: 1 / max(value.magnification, 0.01))
            }
            .onEnded { _ in
                pinchFrom = nil
                tellCamera(model)
            }
    }

    private func doubleTap(_ model: GraphicModel, _ size: CGSize) -> some Gesture {
        SpatialTapGesture(count: 2, coordinateSpace: .local)
            .onEnded { value in
                guard model.takesTaps else { return }
                let frame = WorldFrame(view: cameraView(camera, in: model.world), size: size)
                let p = frame.world(value.location)
                let id = node.id
                store.send { UIEvent.pointer(seq: $0, node: id, phase: "double_tap", x: p.x, y: p.y, pxPerUnit: frame.scale) }
            }
    }
}

/// The gestures of a graphic that takes pointer input (one that only
/// shows a picture leaves every touch to what is around it).
private struct Pointer<D: Gesture, P: Gesture, T: Gesture>: ViewModifier {
    let on: Bool
    let drag: D
    let pinch: P
    let double: T

    func body(content: Content) -> some View {
        if on {
            content
                .gesture(drag)
                .simultaneousGesture(pinch)
                .simultaneousGesture(double)
        } else {
            content
        }
    }
}

/// How large a picture is in its place: the page's main picture as large as
/// its window (less the bars above it) lets it be; others at most as high
/// as the screen asks.
private struct PictureSize: ViewModifier {
    let wheel: Bool
    let limit: Double

    func body(content: Content) -> some View {
        if wheel {
            content.containerRelativeFrame(.vertical, alignment: .top) { length, _ in max(240, length - 150) }
        } else {
            content.frame(maxHeight: limit > 0 ? limit : nil)
        }
    }
}

/// A graphic filling the window (⤢): the same node, a camera of its own;
/// ⤢ again, Esc or Done leaves it.
struct FullWindowGraphic: View {
    let node: UINode
    let store: ScreenStore
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(spacing: 8) {
            HStack {
                Text(node.p.string("alt")).font(.headline).lineLimit(1)
                Spacer()
                Button("Done") { dismiss() }
                    .keyboardShortcut(.cancelAction)
            }
            GraphicNode(node: node, inFullWindow: true)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .padding(12)
        .environment(store)
        #if os(macOS)
        // (a sheet is as large as its content: the window's size)
        .frame(
            minWidth: 640, idealWidth: Self.window.width, minHeight: 480, idealHeight: Self.window.height)
        #endif
    }

    #if os(macOS)
    /// Most of the window the sheet is shown in.
    private static var window: CGSize {
        let frame = NSApp.keyWindow?.contentLayoutRect.size ?? CGSize(width: 1100, height: 800)
        return CGSize(width: max(640, frame.width - 40), height: max(480, frame.height - 40))
    }
    #endif
}
