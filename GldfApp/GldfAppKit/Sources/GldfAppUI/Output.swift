// What a screen shows: texts, values, notices, progress, tables, cards,
// pictures and the views of other engines.
import GldfAppKit
import SwiftUI

struct LabelNode: View {
    let node: UINode

    var body: some View {
        Text(node.p.string("text"))
            .font(font)
            .fontWeight(weight)
            .foregroundStyle(node.tone.color ?? .primary)
            .frame(maxWidth: .infinity, alignment: .leading)
            .fixedSize(horizontal: false, vertical: true)
    }

    private var font: Font {
        switch node.p.string("style") {
        case "title": return .title2
        case "heading": return .headline
        case "caption": return .caption
        case "mono": return .system(.footnote, design: .monospaced)
        default: return .footnote
        }
    }

    private var weight: Font.Weight? {
        switch node.p.string("style") {
        case "title": return .semibold
        default: return (node.tone == .good || node.tone == .error) ? .semibold : nil
        }
    }
}

struct ValueNode: View {
    let node: UINode

    var body: some View {
        let unit = node.p.string("unit")
        let text = unit.isEmpty ? node.p.string("text") : "\(node.p.string("text")) \(unit)"
        let detail = node.p.string("detail")
        switch node.p.string("style") {
        case "card", "big":
            VStack(alignment: .leading, spacing: 2) {
                Text(node.label).font(.caption).foregroundStyle(.secondary)
                Text(text)
                    .font(node.p.string("style") == "big" ? .title.weight(.semibold) : .body.weight(.medium))
                    .monospacedDigit()
                    .foregroundStyle(node.tone.color ?? .primary)
                if !detail.isEmpty { Text(detail).font(.caption).foregroundStyle(.secondary) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(node.p.string("style") == "card" ? 10 : 0)
            .background {
                if node.p.string("style") == "card" {
                    RoundedRectangle(cornerRadius: 8).stroke(.secondary.opacity(0.3))
                }
            }
        default:
            VStack(alignment: .leading, spacing: 1) {
                HStack(alignment: .firstTextBaseline) {
                    Text(node.label).foregroundStyle(.secondary)
                    Spacer(minLength: 8)
                    Text(text).monospacedDigit().foregroundStyle(node.tone.color ?? .primary)
                }
                if !detail.isEmpty { Text(detail).font(.caption).foregroundStyle(.secondary) }
            }
            .font(.footnote)
        }
    }
}

struct NoticeNode: View {
    let node: UINode

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if !node.label.isEmpty {
                Text(node.label).font(.footnote.weight(.semibold))
            }
            Text(node.p.string("text"))
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            let actions = node.actions
            if !actions.isEmpty {
                HStack { ActionButtons(node: node.id, actions: actions) }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(10)
        .background(RoundedRectangle(cornerRadius: 8).stroke(.secondary.opacity(0.3)))
        .overlay(alignment: .leading) {
            if let color = node.tone.color, node.tone != .muted {
                RoundedRectangle(cornerRadius: 2).fill(color).frame(width: 3).padding(.vertical, 6)
            }
        }
    }
}

struct ProgressNode: View {
    let node: UINode
    @Environment(ScreenStore.self) private var store

    var body: some View {
        HStack(spacing: 8) {
            if let fraction = node.p.double("fraction") {
                // (a bar one can read in a row beside buttons, where a
                // layout would give it its smallest width)
                ProgressView(value: min(max(fraction, 0), 1))
                    .frame(minWidth: 120, idealWidth: 220, maxWidth: 420)
            } else {
                ProgressView()
            }
            if !node.p.string("text").isEmpty {
                // (its text whole: "12,500 / 1,000,000")
                Text(node.p.string("text")).font(.footnote).foregroundStyle(.secondary)
                    .lineLimit(1).fixedSize()
            }
            if node.p.bool("cancellable") {
                Button {
                    store.press(node.id)
                } label: {
                    Image(systemName: "xmark.circle")
                }
                .buttonStyle(.plain)
            }
        }
    }
}

struct TableNode: View {
    let node: UINode
    @Environment(ScreenStore.self) private var store

    var body: some View {
        let columns = node.p["columns"].array
        let rows = node.p["rows"].array
        if !rows.isEmpty, columns.contains(where: { $0.bool("editable") }) {
            EditableTable(node: node)
        } else {
            plain(columns, rows)
        }
    }

    @ViewBuilder
    private func plain(_ columns: [JSON], _ rows: [JSON]) -> some View {
        let selection = Set(node.p.strings("selection"))
        let selectable = node.p.bool("selectable")
        // a row keeps its place in the grid only without modifiers of its
        // own: colours, the pick and the tap sit on the cells
        // (columns without names: a list of pairs; the header row is only
        // there to align the columns)
        let named = columns.contains { !$0.string("title").isEmpty || $0.bool("sortable") }
        Grid(alignment: .leading, horizontalSpacing: 10, verticalSpacing: 3) {
            GridRow {
                ForEach(Array(columns.enumerated()), id: \.offset) { i, column in
                    if named {
                        header(column)
                            .foregroundStyle(.secondary)
                            .gridColumnAlignment(alignment(columns, i))
                    } else {
                        Color.clear.frame(width: 1, height: 0)
                            .gridColumnAlignment(alignment(columns, i))
                    }
                }
            }
            if rows.isEmpty {
                Text(node.p.string("empty")).foregroundStyle(.secondary).gridCellColumns(max(columns.count, 1))
            }
            ForEach(Array(rows.enumerated()), id: \.offset) { _, row in
                let key = row.string("key")
                GridRow {
                    ForEach(Array(row["cells"].array.enumerated()), id: \.offset) { _, cell in
                        Text(cell.string ?? "")
                            .foregroundStyle(Tone(rawValue: row.string("tone"))?.color ?? .primary)
                            .background(selection.contains(key) ? Color.accentColor.opacity(0.14) : Color.clear)
                            .onTapGesture {
                                if selectable { store.send { UIEvent.select(seq: $0, node: node.id, keys: [key]) } }
                            }
                    }
                }
            }
        }
        .font(.caption)
        .monospacedDigit()
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func alignment(_ columns: [JSON], _ i: Int) -> HorizontalAlignment {
        guard i < columns.count else { return .leading }
        switch columns[i].string("align") {
        case "end": return .trailing
        case "center": return .center
        default: return .leading
        }
    }

    @ViewBuilder
    private func header(_ column: JSON) -> some View {
        let key = column.string("key")
        let sorted = node.p.string("sort") == key
        let mark = !sorted ? "" : (node.p.bool("descending") ? " ▼" : " ▲")
        if column.bool("sortable") {
            Button(column.string("title") + mark) {
                store.send { UIEvent.sort(seq: $0, node: node.id, column: key, descending: sorted && !node.p.bool("descending")) }
            }
            .buttonStyle(.plain)
        } else {
            Text(column.string("title"))
        }
    }
}

/// A table with cells to edit: columns of fixed width, a field per cell of
/// an editable column, and only the rows in sight built when they are many
/// (an intensity table has 73 rows of 24 values).
struct EditableTable: View {
    let node: UINode
    /// The cell being typed in: its row and column key.
    @FocusState private var focus: String?

    private func width(_ column: JSON) -> CGFloat {
        if !column.bool("editable") { return 76 }
        return column.bool("numeric") ? 58 : 150
    }

    private func trailing(_ column: JSON) -> Bool { column.string("align") == "end" }

    static func cellKey(_ row: String, _ column: String) -> String { row + "\u{1f}" + column }

    var body: some View {
        let columns = node.p["columns"].array
        let rows = node.p["rows"].array
        ScrollView(.horizontal) {
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 4) {
                    ForEach(Array(columns.enumerated()), id: \.offset) { _, column in
                        Text(column.string("title"))
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(.secondary)
                            .frame(width: width(column), alignment: trailing(column) ? .trailing : .leading)
                    }
                }
                if rows.count > 12 {
                    ScrollView(.vertical) {
                        LazyVStack(alignment: .leading, spacing: 2) { lines(columns, rows) }
                    }
                    .frame(maxHeight: 420)
                } else {
                    VStack(alignment: .leading, spacing: 2) { lines(columns, rows) }
                }
            }
        }
        .font(.caption)
        .monospacedDigit()
    }

    @ViewBuilder
    private func lines(_ columns: [JSON], _ rows: [JSON]) -> some View {
        ForEach(Array(rows.enumerated()), id: \.offset) { i, row in
            let key = row.string("key")
            let cells = row["cells"].array
            let name = cells.first?.string ?? ""
            let below = i + 1 < rows.count ? rows[i + 1].string("key") : nil
            HStack(spacing: 4) {
                ForEach(Array(columns.enumerated()), id: \.offset) { j, column in
                    let text = j < cells.count ? (cells[j].string ?? "") : ""
                    if column.bool("editable") {
                        CellField(
                            node: node.id, row: key, column: column.string("key"), text: text,
                            numeric: column.bool("numeric"), trailing: trailing(column),
                            name: column.string("title") + ", " + name,
                            below: below.map { Self.cellKey($0, column.string("key")) }, focus: $focus)
                            .frame(width: width(column))
                    } else {
                        Text(text)
                            .fontWeight(.semibold)
                            .foregroundStyle(Tone(rawValue: row.string("tone"))?.color ?? .primary)
                            .frame(width: width(column), alignment: trailing(column) ? .trailing : .leading)
                    }
                }
            }
        }
    }
}

/// One cell's field: the node's text unless the user is typing in it; what
/// was typed goes to the screen when the field is left or Return is pressed
/// (Return goes on to the cell below). What the screen does not take comes
/// back as it was.
struct CellField: View {
    let node: String
    let row: String
    let column: String
    let text: String
    let numeric: Bool
    let trailing: Bool
    let name: String
    let below: String?
    var focus: FocusState<String?>.Binding
    @Environment(ScreenStore.self) private var store
    @State private var draft = ""

    private var key: String { EditableTable.cellKey(row, column) }

    var body: some View {
        TextField("", text: $draft)
            .textFieldStyle(.plain)
            .multilineTextAlignment(trailing ? .trailing : .leading)
            .padding(.horizontal, 4)
            .padding(.vertical, 2)
            .background(RoundedRectangle(cornerRadius: 4).fill(Color.primary.opacity(focus.wrappedValue == key ? 0.12 : 0.05)))
            .focused(focus, equals: key)
            #if os(iOS)
            .keyboardType(numeric ? .decimalPad : .default)
            #endif
            .accessibilityLabel(name)
            .onAppear { draft = text }
            .onChange(of: text) { _, new in
                if focus.wrappedValue != key { draft = new }
            }
            .onChange(of: focus.wrappedValue) { old, new in
                if old == key, new != key { commit() }
            }
            .onSubmit {
                commit()
                if let below { focus.wrappedValue = below }
            }
    }

    private func commit() {
        guard draft != text else { return }
        let (typed, node, row, column) = (draft, node, row, column)
        store.send { UIEvent.cell(seq: $0, node: node, row: row, column: column, value: typed) }
        // until the screen answers the cell shows what it said last (what
        // it makes of the typed text comes with its answer)
        draft = text
    }
}

struct CardNode: View {
    let node: UINode
    @Environment(ScreenStore.self) private var store
    @Environment(\.colorScheme) private var scheme
    @Environment(\.displayScale) private var scale

    var body: some View {
        Button {
            store.press(node.id)
        } label: {
            VStack(alignment: .leading, spacing: 3) {
                if let picture = ResRef(node.p["picture"]) {
                    CardPicture(res: picture, file: node.p.string("picture_kind") == "image")
                }
                if !node.p.string("icon").isEmpty { Text(node.p.string("icon")).font(.title2) }
                Text(node.p.string("title")).font(.footnote.weight(.semibold))
                if !node.p.string("subtitle").isEmpty {
                    Text(node.p.string("subtitle")).font(.caption).foregroundStyle(.secondary)
                }
                if !node.p.string("badge").isEmpty {
                    Text(node.p.string("badge")).font(.caption2)
                        .padding(.horizontal, 6).padding(.vertical, 1)
                        .background(Color.accentColor.opacity(0.14), in: Capsule())
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(10)
            .background(RoundedRectangle(cornerRadius: 8).stroke(.secondary.opacity(0.3)))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

/// A card's picture: whole, its shape kept, in a 16:9 box of the card's
/// width (an SVG made at the pixels shown, in the theme's ink).
struct CardPicture: View {
    let res: ResRef
    let file: Bool
    @Environment(ScreenStore.self) private var store
    @Environment(\.colorScheme) private var scheme
    @Environment(\.displayScale) private var scale

    var body: some View {
        let _ = store.imageGeneration
        Color.clear
            .aspectRatio(16 / 9, contentMode: .fit)
            .overlay {
                GeometryReader { box in
                    let ink = scheme == .dark ? "#9aa4b2" : "#5b6472"
                    let w = Int(box.size.width * scale), h = Int(box.size.height * scale)
                    if let picture = file ? store.picture(res) : store.image(res, width: w, height: h, ink: ink) {
                        Image(decorative: picture, scale: scale)
                            .resizable()
                            .interpolation(.high)
                            .aspectRatio(contentMode: .fit)
                            .frame(width: box.size.width, height: box.size.height)
                    }
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 6))
    }
}

struct DocumentNode: View {
    let node: UINode

    var body: some View {
        Label(node.p.string("name"), systemImage: "doc")
            .font(.footnote)
    }
}

// MARK: engines

struct ViewportNode: View {
    let node: UINode
    @Environment(\.viewportHost) private var host

    var body: some View {
        if let host {
            host(node.p.string("engine"))
        } else {
            Text(node.p.string("engine")).font(.caption).foregroundStyle(.secondary)
        }
    }
}

// MARK: a row that wraps

/// Children side by side, on as many lines as they need. A row that wraps
/// is a bar: each thing keeps its own size; with `stretch` each line is
/// spread over the full width (a choice's options share it).
struct FlowLayout: Layout {
    var spacing: CGFloat = 8
    var stretch = false

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let rows = arrange(proposal.width ?? .infinity, subviews)
        return CGSize(width: stretch ? (proposal.width ?? rows.width) : rows.width, height: rows.height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let rows = arrange(bounds.width, subviews)
        for (i, frame) in rows.frames.enumerated() {
            subviews[i].place(
                at: CGPoint(x: bounds.minX + frame.minX, y: bounds.minY + frame.minY),
                proposal: ProposedViewSize(frame.size))
        }
    }

    private func arrange(_ width: CGFloat, _ subviews: Subviews) -> (frames: [CGRect], width: CGFloat, height: CGFloat) {
        var frames: [CGRect] = []
        var lines: [[Int]] = [[]]
        var (x, y, lineHeight, widest) = (CGFloat(0), CGFloat(0), CGFloat(0), CGFloat(0))
        for (i, view) in subviews.enumerated() {
            let size = view.sizeThatFits(.unspecified)
            let w = min(size.width, width)
            if x > 0, x + w > width {
                y += lineHeight + spacing
                x = 0
                lineHeight = 0
                lines.append([])
            }
            frames.append(CGRect(x: x, y: y, width: w, height: size.height))
            lines[lines.count - 1].append(i)
            x += w + spacing
            lineHeight = max(lineHeight, size.height)
            widest = max(widest, x - spacing)
        }
        if stretch, width.isFinite {
            for line in lines where !line.isEmpty {
                let used = line.reduce(CGFloat(0)) { $0 + frames[$1].width } + spacing * CGFloat(line.count - 1)
                let extra = max(width - used, 0) / CGFloat(line.count)
                var shift = CGFloat(0)
                for i in line {
                    frames[i].origin.x += shift
                    frames[i].size.width += extra
                    shift += extra
                }
            }
        }
        return (frames, widest, y + lineHeight)
    }
}
