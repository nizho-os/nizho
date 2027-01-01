import QtQuick
import QtTest
import "../../desktop/plasma-launcher/contents/ui" as Launcher

// "Clear" beside the recent apps: once pressed it only asks.
TestCase {
    name: "LauncherAsk"
    Component { id: askC; Launcher.AskOnce {} }
    Component { id: spyC; SignalSpy { signalName: "agreed" } }

    function test_it_asks_once() {
        const ask = createTemporaryObject(askC, this), done = createTemporaryObject(spyC, this, { target: ask })
        ask.press()
        ask.press()
        compare(done.count, 0, "a double click is no answer")
        verify(ask.sure)
        wait(600)
        ask.press()
        compare(done.count, 1)
        verify(!ask.sure)
        ask.press()
        compare(done.count, 1, "it asks again the next time")
        ask.sure = false
        wait(600)
        ask.press()
        compare(done.count, 1, "a question that was taken away has no answer")
    }
}
