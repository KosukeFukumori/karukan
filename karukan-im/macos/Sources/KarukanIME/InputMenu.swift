import Cocoa

/// 入力メニューに出す Karukan の項目を作る。
///
/// メニューは開くたびに作り直されるので、チェックは渡された状態のまま描く。
/// `learningEnabled` が `nil` の間（エンジンの初期化が終わるまで）は切り替え先が
/// 分からないので、学習の項目を選べなくする。
func makeInputMenu(target: KarukanInputController?, learningEnabled: Bool?) -> NSMenu {
    let menu = NSMenu(title: "Karukan")
    menu.autoenablesItems = false

    let learning = NSMenuItem(
        title: "変換を学習する",
        action: #selector(KarukanInputController.toggleLearning(_:)),
        keyEquivalent: "")
    learning.target = target
    learning.state = learningEnabled == true ? .on : .off
    learning.isEnabled = learningEnabled != nil
    menu.addItem(learning)

    let dictionary = NSMenuItem(
        title: "単語登録...",
        action: #selector(KarukanInputController.showUserDictionary(_:)),
        keyEquivalent: "")
    dictionary.target = target
    menu.addItem(dictionary)

    return menu
}

/// 失敗を知らせるダイアログを出す。
///
/// `NSAlert.runModal` は閉じられるまでメインスレッドを占有し、その間どのアプリ
/// でも入力できなくなる。これは macOS 側が表示するので、待たずに戻る。
func showNotice(title: String, message: String) {
    CFUserNotificationDisplayNotice(
        0, kCFUserNotificationCautionAlertLevel, nil, nil, nil,
        title as CFString, message as CFString, nil)
}
