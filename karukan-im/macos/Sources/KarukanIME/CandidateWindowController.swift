import Cocoa

/// Which side of the caret the candidate panel sits on.
///
/// Chosen once per appearance from the full panel height, then kept until
/// the panel hides. Re-deciding from however many candidates are filled in
/// flips the panel above and below the caret as the list grows and shrinks.
enum CandidatePanelSide: Equatable {
    case above
    case below

    /// Below the caret unless a panel of `panelHeight` would extend past the
    /// bottom of `visibleFrame`.
    static func choose(caret: NSRect, panelHeight: CGFloat, visibleFrame: NSRect) -> CandidatePanelSide {
        if caret.origin.y - panelHeight < visibleFrame.origin.y {
            return .above
        }
        return .below
    }

    /// Panel origin, in screen coordinates (y grows upward). Below hangs the
    /// panel from the caret's bottom edge; above sits it on the caret's top.
    func originY(caret: NSRect, panelHeight: CGFloat) -> CGFloat {
        switch self {
        case .above:
            return caret.origin.y + caret.height
        case .below:
            return caret.origin.y - panelHeight
        }
    }
}

/// Shift a panel frame so it stays inside the screen.
///
/// Width still follows the longest candidate. Near the right edge that growth
/// moves the left edge leftward, the way the system Japanese IME does, instead
/// of letting the panel run off the screen. The same for the top and bottom.
enum CandidatePanelFrame {
    static func fitted(_ frame: NSRect, in visibleFrame: NSRect) -> NSRect {
        var frame = frame
        if frame.maxX > visibleFrame.maxX {
            frame.origin.x -= frame.maxX - visibleFrame.maxX
        }
        if frame.minX < visibleFrame.minX {
            frame.origin.x = visibleFrame.minX
        }
        if frame.minY < visibleFrame.minY {
            frame.origin.y = visibleFrame.minY
        }
        if frame.maxY > visibleFrame.maxY {
            frame.origin.y -= frame.maxY - visibleFrame.maxY
        }
        return frame
    }
}

/// A candidate row that paints its own selection background across its full
/// bounds. Rows are given a uniform width (the widest row on the page), so a
/// selected row's highlight is a clean bar rather than one that hugs the text.
private final class RowView: NSView {
    var fillColor: NSColor? {
        didSet { needsDisplay = true }
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard let fillColor else { return }
        fillColor.setFill()
        bounds.fill()
    }
}

/// Custom candidate window (borderless non-activating NSPanel).
///
/// The engine pre-paginates: `show` receives only the visible page plus
/// page metadata, so this controller just renders rows. An optional aux
/// line (reading hint / model info from the engine) is shown as a footer.
///
/// The panel always lays out `rowCapacity` candidate rows — the engine's
/// page size — plus a page-indicator row and an aux row, whether or not
/// those footers have text. Height therefore does not follow the candidate
/// count or whether `[1/4]` is showing. The above/below choice uses that
/// full height and stays put until the panel hides.
///
/// Each row places the number, candidate text, and (optional) description at
/// fixed x offsets computed from the widest number and widest candidate on the
/// page. Because the offsets are the same on every row, the candidate and
/// description columns line up regardless of number width — `1.` and `2.`
/// render at different widths in the proportional system font, which would
/// otherwise make the candidate text start at a different x per row.
class CandidateWindowController {
    // Visual scale of the panel. Candidate rows use a larger type size
    // than the footers (page indicator / aux line), matching the system
    // Japanese IME's proportions.
    private static let candidateFontSize: CGFloat = 18
    private static let footerFontSize: CGFloat = 13
    private static let minPanelWidth: CGFloat = 160
    // Horizontal gaps between the aligned columns (points).
    private static let numberGap: CGFloat = 6
    private static let descriptionGap: CGFloat = 16
    // Uniform height for every candidate row.
    private static let rowHeight: CGFloat = 25

    /// Rows reserved on every appearance. Matches
    /// `CandidateList::DEFAULT_PAGE_SIZE` in karukan-im: the engine never
    /// sends more than this many candidates in one `show`.
    static let rowCapacity = 9

    private let panel: NSPanel
    private let stackView: NSStackView
    private var rowViews: [NSView] = []
    private var auxText: String?
    /// Side chosen for the current appearance. Nil while the panel is hidden.
    private var side: CandidatePanelSide?

    private struct PageState {
        let candidates: [CandidateItem]
        let cursor: Int
        let page: Int
        let totalPages: Int
    }
    private var pageState: PageState?

    /// Height of the page-indicator and aux rows. Both are always reserved,
    /// so `[1/4]` appearing does not make the panel taller.
    private static let footerRowHeight: CGFloat = {
        let label = NSTextField(labelWithString: "[1/4]")
        label.font = NSFont.systemFont(ofSize: footerFontSize)
        return ceil(label.intrinsicContentSize.height)
    }()

    /// Precomputed column geometry shared by every row on a page. All values
    /// are x offsets (points) from the row's leading edge.
    private struct ColumnLayout {
        let candidateX: CGFloat
        let descriptionX: CGFloat?
        let rowWidth: CGFloat
    }

    init() {
        panel = NSPanel(
            contentRect: NSRect(x: 0, y: 0, width: 200, height: 100),
            styleMask: [.nonactivatingPanel, .borderless],
            backing: .buffered,
            defer: true
        )
        panel.level = .popUpMenu
        panel.hidesOnDeactivate = false
        panel.isOpaque = false
        panel.backgroundColor = NSColor.windowBackgroundColor
        panel.ignoresMouseEvents = true

        stackView = NSStackView()
        stackView.orientation = .vertical
        stackView.alignment = .leading
        stackView.spacing = 4
        stackView.edgeInsets = NSEdgeInsets(top: 8, left: 12, bottom: 8, right: 12)
        stackView.translatesAutoresizingMaskIntoConstraints = false

        // Top and leading only. Pinning every edge makes the stack take the
        // panel's current size, so fittingSize comes back short and the
        // footer draws outside the panel (or gets clipped at the screen edge).
        panel.contentView?.addSubview(stackView)
        if let contentView = panel.contentView {
            NSLayoutConstraint.activate([
                stackView.topAnchor.constraint(equalTo: contentView.topAnchor),
                stackView.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            ])
        }
    }

    var isVisible: Bool { panel.isVisible }

    /// Frame after the latest layout. Tests use this to check that the
    /// panel does not move when the candidate count changes.
    var testingFrame: NSRect { panel.frame }

    /// `cursorRect: nil` reuses the rect from the previous `show` — the
    /// caller can skip its (synchronous, per-keystroke) client IPC while
    /// the panel is already on screen, since the composition anchor
    /// doesn't move mid-composition.
    func show(
        candidates: [CandidateItem], cursor: Int, page: Int, totalPages: Int, cursorRect: NSRect?
    ) {
        pageState = PageState(
            candidates: candidates, cursor: cursor, page: page, totalPages: totalPages)
        render(cursorRect: cursorRect)
    }

    /// Update the aux footer; re-renders in place if the window is visible.
    /// Pass `deferRender: true` when a `show`/`hide` follows in the same
    /// action batch, so the panel is rendered once per batch instead of
    /// once for the aux change and again for the candidates.
    func setAux(_ text: String?, deferRender: Bool = false) {
        auxText = text
        if !deferRender, panel.isVisible, pageState != nil {
            render(cursorRect: nil)
        }
    }

    func hide() {
        pageState = nil
        side = nil
        panel.orderOut(nil)
    }

    private func render(cursorRect: NSRect?) {
        clearRows()
        guard let state = pageState else {
            hide()
            return
        }
        // An empty list still renders while the aux footer has text: a
        // source-filtered view narrowed to an empty source must show its
        // 「候補なし」 footer, not a silently vanishing panel.
        if state.candidates.isEmpty && (auxText ?? "").isEmpty {
            hide()
            return
        }

        let layout = columnLayout(for: state.candidates)
        let slots = max(state.candidates.count, Self.rowCapacity)
        for index in 0..<slots {
            if index < state.candidates.count {
                addCandidateRow(
                    state.candidates[index], number: index + 1,
                    selected: index == state.cursor, layout: layout)
            } else {
                addBlankRow()
            }
        }
        let pageText = state.totalPages > 1 ? "[\(state.page + 1)/\(state.totalPages)]" : ""
        addFooterLabel(pageText)
        addFooterLabel(auxText ?? "")

        positionPanel(cursorRect: cursorRect)
    }

    private func clearRows() {
        for view in rowViews {
            stackView.removeArrangedSubview(view)
            view.removeFromSuperview()
        }
        rowViews.removeAll()
    }

    /// Measure the page's columns. The candidate column starts past the widest
    /// `N.`, and the description column (when any candidate has one) starts past
    /// the widest candidate text. These offsets are shared by every row, which
    /// is what keeps the columns aligned.
    private func columnLayout(for candidates: [CandidateItem]) -> ColumnLayout {
        let candidateFont = NSFont.systemFont(ofSize: Self.candidateFontSize)
        let descriptionFont = NSFont.systemFont(ofSize: Self.footerFontSize)

        func width(_ string: String, _ font: NSFont) -> CGFloat {
            ceil((string as NSString).size(withAttributes: [.font: font]).width)
        }

        // `indices`, not `1...count`: an empty page (a 「候補なし」 view) has
        // no numbers to measure, and `1...0` is not a valid range.
        let numberWidth =
            candidates.indices.map { width("\($0 + 1).", candidateFont) }.max() ?? 0
        let candidateWidth = candidates.map { width($0.text, candidateFont) }.max() ?? 0
        let descriptions = candidates.compactMap { $0.description }
        let descriptionWidth = descriptions.map { width($0, descriptionFont) }.max() ?? 0

        let candidateX = numberWidth + Self.numberGap
        if descriptions.isEmpty {
            return ColumnLayout(
                candidateX: candidateX, descriptionX: nil,
                rowWidth: candidateX + candidateWidth)
        }
        let descriptionX = candidateX + candidateWidth + Self.descriptionGap
        return ColumnLayout(
            candidateX: candidateX, descriptionX: descriptionX,
            rowWidth: descriptionX + descriptionWidth)
    }

    private func addCandidateRow(
        _ candidate: CandidateItem, number: Int, selected: Bool, layout: ColumnLayout
    ) {
        let row = RowView()
        row.translatesAutoresizingMaskIntoConstraints = false
        row.fillColor = selected ? NSColor.selectedContentBackgroundColor : nil

        let textColor: NSColor = selected ? .white : .labelColor
        let numberLabel = makeLabel(
            "\(number).", size: Self.candidateFontSize, color: textColor)
        let candidateLabel = makeLabel(
            candidate.text, size: Self.candidateFontSize, color: textColor)
        row.addSubview(numberLabel)
        row.addSubview(candidateLabel)

        var constraints: [NSLayoutConstraint] = [
            row.heightAnchor.constraint(equalToConstant: Self.rowHeight),
            row.widthAnchor.constraint(equalToConstant: layout.rowWidth),
            numberLabel.leadingAnchor.constraint(equalTo: row.leadingAnchor),
            numberLabel.centerYAnchor.constraint(equalTo: row.centerYAnchor),
            candidateLabel.leadingAnchor.constraint(
                equalTo: row.leadingAnchor, constant: layout.candidateX),
            candidateLabel.centerYAnchor.constraint(equalTo: row.centerYAnchor),
        ]

        if let descriptionX = layout.descriptionX, let description = candidate.description {
            let descColor: NSColor =
                selected ? NSColor.white.withAlphaComponent(0.8) : .secondaryLabelColor
            let descriptionLabel = makeLabel(
                description, size: Self.footerFontSize, color: descColor)
            row.addSubview(descriptionLabel)
            constraints.append(
                descriptionLabel.leadingAnchor.constraint(
                    equalTo: row.leadingAnchor, constant: descriptionX))
            constraints.append(
                descriptionLabel.centerYAnchor.constraint(equalTo: row.centerYAnchor))
        }

        NSLayoutConstraint.activate(constraints)
        stackView.addArrangedSubview(row)
        rowViews.append(row)
    }

    /// An empty slot the height of a candidate row, so a short page and a
    /// full page produce the same panel height.
    private func addBlankRow() {
        let row = NSView()
        row.translatesAutoresizingMaskIntoConstraints = false
        row.heightAnchor.constraint(equalToConstant: Self.rowHeight).isActive = true
        stackView.addArrangedSubview(row)
        rowViews.append(row)
    }

    /// A single-line, non-wrapping label pinned to its intrinsic width.
    private func makeLabel(_ string: String, size: CGFloat, color: NSColor) -> NSTextField {
        let label = NSTextField(labelWithString: string)
        label.font = NSFont.systemFont(ofSize: size)
        label.textColor = color
        label.maximumNumberOfLines = 1
        label.lineBreakMode = .byClipping
        label.drawsBackground = false
        label.translatesAutoresizingMaskIntoConstraints = false
        return label
    }

    private func addFooterLabel(_ text: String) {
        let label = NSTextField(labelWithString: text)
        label.font = NSFont.systemFont(ofSize: Self.footerFontSize)
        label.textColor = NSColor.secondaryLabelColor
        label.maximumNumberOfLines = 1
        label.lineBreakMode = .byTruncatingTail
        label.translatesAutoresizingMaskIntoConstraints = false
        label.setContentCompressionResistancePriority(.required, for: .vertical)
        label.heightAnchor.constraint(equalToConstant: Self.footerRowHeight).isActive = true
        stackView.addArrangedSubview(label)
        rowViews.append(label)
    }

    private var lastCursorRect: NSRect = .zero

    private func positionPanel(cursorRect: NSRect?) {
        if let rect = cursorRect {
            lastCursorRect = rect
        }
        let caret = lastCursorRect

        stackView.layoutSubtreeIfNeeded()
        let contentSize = stackView.fittingSize
        let panelWidth = max(contentSize.width, Self.minPanelWidth)
        let panelHeight = contentSize.height

        guard caret != .zero else {
            panel.setFrame(
                NSRect(x: 100, y: 100, width: panelWidth, height: panelHeight), display: true)
            panel.orderFront(nil)
            return
        }

        let screen = Self.screen(containing: caret)
        if side == nil {
            if let screen {
                side = CandidatePanelSide.choose(
                    caret: caret, panelHeight: panelHeight, visibleFrame: screen.visibleFrame)
            } else {
                side = .below
            }
        }
        let originY = (side ?? .below).originY(caret: caret, panelHeight: panelHeight)
        var frame = NSRect(x: caret.origin.x, y: originY, width: panelWidth, height: panelHeight)
        if let screen {
            frame = CandidatePanelFrame.fitted(frame, in: screen.visibleFrame)
        }

        panel.setFrame(frame, display: true)
        panel.orderFront(nil)
    }

    /// The screen the caret is on. `NSScreen.main` is the screen with the
    /// keyboard focus, which is not necessarily the one under the caret.
    private static func screen(containing caret: NSRect) -> NSScreen? {
        NSScreen.screens.first { $0.frame.intersects(caret) } ?? NSScreen.main
    }
}
