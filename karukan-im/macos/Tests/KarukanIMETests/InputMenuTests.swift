import XCTest

@testable import KarukanIME

final class InputMenuTests: XCTestCase {
    func testLearningItemShowsTheCurrentState() throws {
        for (enabled, state) in [(true, NSControl.StateValue.on), (false, .off)] {
            let item = try XCTUnwrap(
                makeInputMenu(target: nil, learningEnabled: enabled).items.first)
            XCTAssertEqual(item.state, state)
            XCTAssertTrue(item.isEnabled)
        }
    }

    func testLearningItemIsDisabledUntilTheEngineIsReady() throws {
        let menu = makeInputMenu(target: nil, learningEnabled: nil)
        XCTAssertFalse(try XCTUnwrap(menu.items.first).isEnabled)
        // 単語登録はエンジンの初期化を待たずに使える
        XCTAssertTrue(try XCTUnwrap(menu.items.last).isEnabled)
    }

    func testControllerRespondsToEveryItem() {
        for item in makeInputMenu(target: nil, learningEnabled: true).items {
            XCTAssertTrue(KarukanInputController.instancesRespond(to: item.action))
        }
    }
}
