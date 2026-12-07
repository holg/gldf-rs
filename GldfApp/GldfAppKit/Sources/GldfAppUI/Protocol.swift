// The protocol of shared screens (Rust: gldf_rs_app::ui) as Swift values.
// A screen is a flat table of nodes addressed by id; a reply from the
// session carries the nodes that changed. Nothing here knows a tool.
import Foundation

/// A JSON value (a node's own properties stay as sent: a renderer reads
/// what it knows and ignores the rest).
public enum JSON: Equatable, Sendable {
    case null
    case bool(Bool)
    case number(Double)
    case string(String)
    case array([JSON])
    case object([String: JSON])

    /// The value as `JSONSerialization` takes it.
    public var foundation: Any {
        switch self {
        case .null: return NSNull()
        case .bool(let b): return b
        case .number(let n): return n
        case .string(let s): return s
        case .array(let a): return a.map(\.foundation)
        case .object(let o): return o.mapValues(\.foundation)
        }
    }

    /// The value as JSON text (what Rust reads back).
    public var text: String {
        guard let data = try? JSONSerialization.data(withJSONObject: foundation, options: [.fragmentsAllowed]),
              let text = String(data: data, encoding: .utf8) else { return "null" }
        return text
    }

    /// JSON text as a value; nil when it is none.
    public static func parse(_ text: String) -> JSON? {
        (try? JSONSerialization.jsonObject(with: Data(text.utf8), options: [.fragmentsAllowed])).map(JSON.init(read:))
    }

    /// What `JSONSerialization` read, as a value. (Read in one pass: a
    /// reply is taken in on every event, on slow devices too.)
    public init(read value: Any) {
        switch value {
        case let text as String:
            self = .string(text)
        case let number as NSNumber:
            // (true and false are numbers of a type of their own)
            self = CFGetTypeID(number) == CFBooleanGetTypeID() ? .bool(number.boolValue) : .number(number.doubleValue)
        case let list as [Any]:
            self = .array(list.map(JSON.init(read:)))
        case let fields as [String: Any]:
            self = .object(fields.mapValues(JSON.init(read:)))
        default:
            self = .null
        }
    }

    /// A count or a revision (at most 53 bits: exact as a JSON number).
    var count: UInt64 {
        guard let n = double, n >= 0, n < 9_007_199_254_740_992 else { return 0 }
        return UInt64(n)
    }

    public subscript(key: String) -> JSON {
        if case .object(let o) = self { return o[key] ?? .null }
        return .null
    }

    public var bool: Bool? { if case .bool(let b) = self { return b } else { return nil } }
    public var double: Double? { if case .number(let n) = self { return n } else { return nil } }
    public var string: String? { if case .string(let s) = self { return s } else { return nil } }
    public var array: [JSON] { if case .array(let a) = self { return a } else { return [] } }
    public var isNull: Bool { self == .null }

    public func string(_ key: String) -> String { self[key].string ?? "" }
    public func bool(_ key: String, default value: Bool = false) -> Bool { self[key].bool ?? value }
    public func double(_ key: String) -> Double? { self[key].double }
    public func strings(_ key: String) -> [String] { self[key].array.compactMap(\.string) }
}

/// The protocol this renderer is written for (`docs/ui-protocol.md`): the
/// library's `screenProtocol()` must say the same.
public let rendererProtocol: UInt32 = 1

/// The node kinds of protocol v1.
public enum NodeKind: String, CaseIterable, Sendable {
    case screen, split, section, stack, tabs, list, divider
    case number, choice, toggle, text
    case textArea = "text_area"
    case button
    case filePick = "file_pick"
    case label, value, notice, progress, table, card, document
    case graphic, viewport
    case dialog
    /// A kind this renderer does not know (a newer protocol): drawn as nothing.
    case unknown
}

public enum Tone: String, Sendable {
    case normal, muted, accent, good, warning, error
}

/// One option of a choice, a tab bar or a menu.
public struct UIOption: Identifiable, Equatable, Sendable {
    public let key: String
    public let label: String
    public let group: String
    public let icon: String
    public let color: String
    public let enabled: Bool
    public var id: String { key }

    init(_ j: JSON) {
        key = j.string("key")
        label = j.string("label")
        group = j.string("group")
        icon = j.string("icon")
        color = j.string("color")
        enabled = j.bool("enabled", default: true)
    }
}

/// A small button of a screen, a notice or a dialog.
public struct UIAction: Identifiable, Equatable, Sendable {
    public let id: String
    public let title: String
    public let icon: String
    public let enabled: Bool
    public let style: String

    init(_ j: JSON) {
        id = j.string("id")
        title = j.string("title")
        icon = j.string("icon")
        enabled = j.bool("enabled", default: true)
        style = j.string("style")
    }
}

/// A resource as a node names it: fetched again when `rev` changes.
public struct ResRef: Hashable, Sendable {
    public let id: String
    public let rev: UInt64

    init?(_ j: JSON) {
        guard let id = j["id"].string else { return nil }
        self.id = id
        self.rev = j["rev"].count
    }
}

/// One node of a screen.
public struct UINode: Identifiable, Equatable, Sendable {
    public let id: String
    public let kind: NodeKind
    /// The kind's name as sent (for `unknown`).
    public let kindName: String
    /// The kind's own properties.
    public let p: JSON
    public let children: [String]
    public let label: String
    public let help: String
    public let enabled: Bool
    public let tone: Tone
    public let facts: [String: String]
    public let hook: String

    /// A node as it is sent (`{"id":…,"k":…,"p":{…},"c":[…],…}`); nil
    /// without an id or a kind.
    public init?(_ j: JSON) {
        guard let id = j["id"].string, let kindName = j["k"].string else { return nil }
        self.id = id
        self.kindName = kindName
        kind = NodeKind(rawValue: kindName) ?? .unknown
        if case .object = j["p"] { p = j["p"] } else { p = .object([:]) }
        children = j.strings("c")
        label = j.string("label")
        help = j.string("help")
        enabled = j.bool("enabled", default: true)
        tone = Tone(rawValue: j.string("tone")) ?? .normal
        if case .object(let said) = j["facts"] {
            facts = said.compactMapValues(\.string)
        } else {
            facts = [:]
        }
        hook = j.string("hook")
    }

    public var options: [UIOption] { p["options"].array.map(UIOption.init) }
    public var actions: [UIAction] { p["actions"].array.map(UIAction.init) }
    public var menu: [UIOption] { p["menu"].array.map(UIOption.init) }
}

/// The nodes that changed from one revision of a screen to the next.
public struct UIPatch: Sendable {
    public let rev: UInt64
    public let ack: UInt64
    public let root: String
    public let changed: [UINode]
    public let removed: [String]

    public init(_ j: JSON) {
        rev = j["rev"].count
        ack = j["ack"].count
        root = j["root"].string ?? "root"
        changed = j["changed"].array.compactMap(UINode.init)
        removed = j.strings("removed")
    }
}

/// What a screen asks its shell to do (`fx` says what; the rest as sent).
public struct ShellEffect: Equatable, Sendable {
    public let fx: String
    public let fields: JSON

    public init(_ j: JSON) {
        fields = j
        fx = j.string("fx")
    }

    /// An intent's name (`fx == "intent"`), else "".
    public var intent: String { fx == "intent" ? fields.string("name") : "" }
    public var arg: JSON { fields["arg"] }
}

/// What the session answers: the changes and the effects.
public struct UIReply: Sendable {
    public let patch: UIPatch
    public let effects: [ShellEffect]

    public init(_ j: JSON) {
        patch = UIPatch(j["patch"])
        effects = j["effects"].array.map(ShellEffect.init)
    }

    /// A reply as the session writes it; nil when it is no JSON object
    /// with a patch.
    public static func decode(_ json: String) -> UIReply? {
        guard let read = JSON.parse(json), case .object = read["patch"] else { return nil }
        return UIReply(read)
    }
}

/// An event for the screen, as JSON text.
public enum UIEvent {
    static func json(_ fields: [String: Any]) -> String {
        guard let data = try? JSONSerialization.data(withJSONObject: fields),
              let text = String(data: data, encoding: .utf8) else { return "{}" }
        return text
    }

    /// A control's new value (`live`: more will follow).
    public static func change(seq: UInt64, node: String, value: Any, live: Bool = false) -> String {
        json(["seq": seq, "node": node, "e": "change", "value": value, "phase": live ? "live" : "commit"])
    }

    /// A button, a card, an action or a menu item (`item`).
    public static func press(seq: UInt64, node: String, item: String = "") -> String {
        json(["seq": seq, "node": node, "e": "press", "item": item])
    }

    public static func open(seq: UInt64, node: String, open: Bool) -> String {
        json(["seq": seq, "node": node, "e": "open", "open": open])
    }

    public static func select(seq: UInt64, node: String, keys: [String]) -> String {
        json(["seq": seq, "node": node, "e": "select", "keys": keys])
    }

    public static func sort(seq: UInt64, node: String, column: String, descending: Bool) -> String {
        json(["seq": seq, "node": node, "e": "sort", "column": column, "descending": descending])
    }

    public static func dismiss(seq: UInt64, node: String) -> String {
        json(["seq": seq, "node": node, "e": "dismiss"])
    }

    /// A cell of an editable column was changed: what was typed.
    public static func cell(seq: UInt64, node: String, row: String, column: String, value: String) -> String {
        json(["seq": seq, "node": node, "e": "cell", "row": row, "column": column, "value": value])
    }

    /// A handle of a graphic grabbed, moved, let go or tapped (`phase`:
    /// down, move, up, tap, cancel), in the graphic's world.
    public static func handle(seq: UInt64, node: String, handle: String, phase: String, x: Double, y: Double) -> String {
        json(["seq": seq, "node": node, "e": "handle", "handle": handle, "phase": phase, "x": x, "y": y])
    }

    /// A pointer on a graphic's empty space (`phase`: tap, double_tap, down,
    /// move, up, cancel), in its world.
    public static func pointer(seq: UInt64, node: String, phase: String, x: Double, y: Double, pxPerUnit: Double) -> String {
        json(["seq": seq, "node": node, "e": "pointer", "phase": phase, "x": x, "y": y, "px_per_unit": pxPerUnit, "button": 0, "mods": 0])
    }

    /// Where a graphic's camera stands: the world rectangle it shows.
    public static func camera(seq: UInt64, node: String, world: [Double], pxPerUnit: Double) -> String {
        json(["seq": seq, "node": node, "e": "camera", "world": world, "px_per_unit": pxPerUnit])
    }
}
