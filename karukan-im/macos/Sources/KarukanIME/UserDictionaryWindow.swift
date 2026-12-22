import Cocoa
import SwiftUI

/// 一覧の 1 行。
struct UserDictionaryRow: Hashable, Identifiable {
    let word: UserWord
    /// 語が入っている辞書ファイルの名前。この画面で登録した語は `nil`。
    let file: String?

    var id: Self { self }
    var isRemovable: Bool { file == nil }
}

/// 単語登録画面の状態。語の検査と保存はエンジンが行い、ここでは結果を映すだけ。
final class UserDictionaryModel: ObservableObject {
    struct Status: Equatable {
        let text: String
        let isError: Bool
    }

    /// この画面で登録した語を新しい順に並べ、その後ろに辞書ファイルの語を置く。
    @Published private(set) var rows: [UserDictionaryRow] = []
    /// 一覧に出していない語があるか。
    @Published private(set) var isOmitted = false
    @Published private(set) var status: Status?
    @Published var surface = ""
    @Published var reading = ""
    @Published var selection: Set<UserDictionaryRow> = []

    /// 選んだ行のうち、この画面で削除できる語。
    var removableSelection: [UserWord] {
        selection.filter(\.isRemovable).map(\.word)
    }

    private let client: EngineClient

    init(client: EngineClient) {
        self.client = client
    }

    func reload() {
        status = nil
        client.listUserWordsAsync { [weak self] in self?.apply($0, success: nil) }
    }

    /// 入力欄の語を登録する。登録できたら、続けて次の語を入力できるよう欄を空にする。
    func add() {
        let word = UserWord(reading: reading, surface: surface)
        client.addUserWordAsync(word) { [weak self] result in
            guard let self, self.apply(result, success: "「\(word.surface)」を登録しました。") else {
                return
            }
            self.surface = ""
            self.reading = ""
        }
    }

    func removeSelection() {
        let removed = removableSelection
        guard !removed.isEmpty else { return }
        client.removeUserWordsAsync(removed) { [weak self] in
            self?.apply($0, success: "\(removed.count)語を削除しました。")
        }
    }

    @discardableResult
    private func apply(_ result: Result<UserWordsResult, EngineError>, success: String?) -> Bool {
        switch result {
        case .success(let list):
            rows =
                list.words.reversed().map { UserDictionaryRow(word: $0, file: nil) }
                + list.imported.map {
                    UserDictionaryRow(
                        word: UserWord(reading: $0.reading, surface: $0.surface), file: $0.file)
                }
            isOmitted = list.importedOmitted
            selection.formIntersection(rows)
            status = success.map { Status(text: $0, isError: false) }
            return true
        case .failure(let error):
            status = Status(text: error.message, isError: true)
            return false
        }
    }
}

struct UserDictionaryView: View {
    private enum Field {
        case surface, reading
    }

    @ObservedObject var model: UserDictionaryModel
    @FocusState private var focus: Field?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 8, verticalSpacing: 8) {
                GridRow {
                    Text("単語")
                    TextField("単語", text: $model.surface, prompt: Text("例: Rust"))
                        .focused($focus, equals: .surface)
                        .onSubmit { focus = .reading }
                }
                GridRow {
                    Text("よみ")
                    TextField("よみ", text: $model.reading, prompt: Text("例: らすと"))
                        .focused($focus, equals: .reading)
                        .onSubmit(add)
                }
            }
            .textFieldStyle(.roundedBorder)

            HStack {
                if let status = model.status {
                    Text(status.text)
                        .foregroundStyle(status.isError ? Color.red : Color.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer()
                Button("登録", action: add)
                    .buttonStyle(.borderedProminent)
            }

            Table(model.rows, selection: $model.selection) {
                TableColumn("単語", value: \.word.surface)
                TableColumn("よみ", value: \.word.reading)
                TableColumn("登録元") { row in
                    Text(row.file ?? "この画面")
                        .foregroundStyle(.secondary)
                        .help(row.file ?? "")
                }
            }
            .onDeleteCommand(perform: model.removeSelection)

            HStack {
                Text(note)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                Spacer()
                Button("削除", action: model.removeSelection)
                    .disabled(model.removableSelection.isEmpty)
            }
        }
        .padding(16)
        .frame(minWidth: 420, minHeight: 360)
        .onAppear { focus = .surface }
    }

    private var note: String {
        let removable = "削除できるのは、この画面で登録した単語だけです。"
        guard model.isOmitted else { return removable }
        return removable + "辞書ファイルの単語が多いため、一部は表示していません。"
    }

    private func add() {
        model.add()
        focus = .surface
    }
}

/// 単語登録画面のウィンドウ。入力メニューから何度開いても 1 枚だけ使う。
final class UserDictionaryWindowController: NSWindowController, NSWindowDelegate {
    static let shared = UserDictionaryWindowController(
        model: UserDictionaryModel(client: engineClient))

    private let model: UserDictionaryModel

    init(model: UserDictionaryModel) {
        self.model = model
        let window = NSWindow(
            contentViewController: NSHostingController(rootView: UserDictionaryView(model: model)))
        window.title = "Karukan 単語登録"
        window.styleMask = [.titled, .closable, .resizable]
        window.setContentSize(NSSize(width: 540, height: 480))
        window.isReleasedWhenClosed = false
        window.center()
        super.init(window: window)
        window.delegate = self
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) は使わない")
    }

    func show() {
        model.reload()
        // IME は Info.plist の LSBackgroundOnly により前面に出られない。画面を
        // 開いている間だけ、Dock に出ないアプリとして前面に出られるようにする。
        NSApp.setActivationPolicy(.accessory)
        NSApp.activate(ignoringOtherApps: true)
        showWindow(nil)
        window?.makeKeyAndOrderFront(nil)
    }

    func windowWillClose(_ notification: Notification) {
        NSApp.setActivationPolicy(.prohibited)
    }
}
