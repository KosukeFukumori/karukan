import Combine
import XCTest

@testable import KarukanIME

/// 単語登録画面と学習の切り替えを、実際の karukan-imserver で確かめる。HOME を
/// 一時ディレクトリにするので、利用者の辞書や設定には触れない。
final class UserDictionaryTests: XCTestCase {
    private var home: URL!
    private var process: EngineProcess!
    private var client: EngineClient!

    override func setUpWithError() throws {
        guard let path = TransportTests.serverBinaryPath() else {
            throw XCTSkip("karukan-imserver not built")
        }
        home = FileManager.default.temporaryDirectory
            .appendingPathComponent("karukan-tests-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
        process = EngineProcess(serverPath: path, environment: ["HOME": home.path])
        client = EngineClient(serverProcess: process, autoInit: false)
        process.start()
        client.startReaderLoop()
    }

    override func tearDownWithError() throws {
        process?.stop()
        if let home {
            try FileManager.default.removeItem(at: home)
        }
    }

    /// `publisher` の値が `condition` を満たすまで待つ。
    private func wait<T>(
        for publisher: Published<T>.Publisher, _ condition: @escaping (T) -> Bool
    ) {
        let met = expectation(description: "condition met")
        let subscription = publisher.first(where: condition).sink { _ in met.fulfill() }
        wait(for: [met], timeout: 5.0)
        subscription.cancel()
    }

    func testRegisterAndRemoveWords() {
        let model = UserDictionaryModel(client: client)
        let rust = UserWord(reading: "らすと", surface: "Rust")
        let heart = UserWord(reading: "はあと", surface: "♥")
        let own = { (word: UserWord) in UserDictionaryRow(word: word, file: nil) }
        for word in [rust, heart] {
            model.surface = word.surface
            model.reading = word.reading
            model.add()
            wait(for: model.$rows) { $0.contains(own(word)) }
            wait(for: model.$reading) { $0.isEmpty }
        }
        XCTAssertEqual(model.rows, [own(heart), own(rust)])
        XCTAssertEqual(model.surface, "")
        XCTAssertEqual(model.status?.isError, false)

        // 画面を開き直しても残っている
        let reopened = UserDictionaryModel(client: client)
        reopened.reload()
        wait(for: reopened.$rows) { $0 == [own(heart), own(rust)] }

        model.selection = [own(rust)]
        model.removeSelection()
        wait(for: model.$rows) { $0 == [own(heart)] }
        XCTAssertTrue(model.selection.isEmpty)
    }

    func testImportedWordsAreShownButNotRemoved() throws {
        let directory = home.appendingPathComponent(
            "Library/Application Support/com.karukan.karukan-im/user_dicts")
        try FileManager.default.createDirectory(
            at: directory, withIntermediateDirectories: true)
        let file = directory.appendingPathComponent("google.txt")
        let content = "らすと\tRust\t名詞\t\n"
        try content.write(to: file, atomically: true, encoding: .utf8)

        // 同じ語を画面でも登録すると、2 行に分かれて出る
        let model = UserDictionaryModel(client: client)
        let word = UserWord(reading: "らすと", surface: "Rust")
        let own = UserDictionaryRow(word: word, file: nil)
        let imported = UserDictionaryRow(word: word, file: "google.txt")
        model.surface = word.surface
        model.reading = word.reading
        model.add()
        wait(for: model.$rows) { $0 == [own, imported] }

        // 辞書ファイルの語だけを選んでも、削除の対象にならない
        model.selection = [imported]
        XCTAssertTrue(model.removableSelection.isEmpty)
        model.selection = [own, imported]
        model.removeSelection()
        wait(for: model.$rows) { $0 == [imported] }
        XCTAssertEqual(try String(contentsOf: file, encoding: .utf8), content)
    }

    func testRejectedWordKeepsTheInput() {
        let model = UserDictionaryModel(client: client)
        model.surface = "語"
        model.reading = "語"
        model.add()
        wait(for: model.$status) { $0?.isError == true }
        XCTAssertEqual(model.status?.text, "よみに漢字は使えません。ひらがなで入力してください。")
        XCTAssertEqual(model.surface, "語")
        XCTAssertTrue(model.rows.isEmpty)
    }

    func testToggleLearning() {
        XCTAssertNil(client.learningEnabled)
        for enabled in [false, true] {
            let done = expectation(description: "learning switched")
            client.setLearningAsync(enabled: enabled) { _ in done.fulfill() }
            wait(for: [done], timeout: 5.0)
            XCTAssertEqual(client.learningEnabled, enabled)
        }
    }
}
