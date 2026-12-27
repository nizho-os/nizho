#include "decision.h"

#include <cstdio>
#include <string>

using namespace NizhoGestures;

static int failures = 0;
#define CHECK(cond) do { if (!(cond)) { std::printf("FAIL line %d: %s\n", __LINE__, #cond); ++failures; } } while (0)

// KWin's side of a swipe, after GestureRecognizer::updateSwipeGesture in 6.8.4: the axis is fixed
// at 5 units, the direction is the sign of the sum on that axis. Keeps every direction it saw.
struct Recognizer {
    double x = 0, y = 0;
    int axis = 0;
    bool seen[5] = {};
    void update(double dx, double dy)
    {
        x += dx;
        y += dy;
        const int now = axis ? axis : (std::abs(x) >= std::abs(y) ? 1 : 2);
        if (std::abs(x) >= 5 || std::abs(y) >= 5) {
            axis = now;
        }
        seen[int(now == 1 ? (x < 0 ? Direction::Left : Direction::Right) : (y < 0 ? Direction::Up : Direction::Down))] = true;
    }
    bool onlySaw(Direction direction) const
    {
        for (int i = 1; i <= 4; ++i) {
            if (seen[i] != (i == int(direction))) {
                return false;
            }
        }
        return true;
    }
    bool sawNothing() const
    {
        return !seen[1] && !seen[2] && !seen[3] && !seen[4];
    }
};

struct Step {
    double dx, dy;
};
static Step toward(Direction direction, double distance)
{
    switch (direction) {
    case Direction::Up:
        return {0, -distance};
    case Direction::Down:
        return {0, distance};
    case Direction::Left:
        return {-distance, 0};
    case Direction::Right:
        return {distance, 0};
    default:
        return {0, 0};
    }
}

static void move(Swipe &swipe, Recognizer &kwin, Step way, int steps = 30)
{
    for (int i = 0; i < steps; ++i) {
        const auto update = swipe.update(way.dx / steps, way.dy / steps);
        if (update.pass) {
            kwin.update(update.dx, update.dy);
        }
    }
}

static bool near(double a, double b)
{
    return std::abs(a - b) < 0.02;
}

static const char *const words[] = {"none", "up", "down", "left", "right"};

// Every direction swiped with every one of the sixteen sets of changed directions, for three and
// four fingers, with one and with two rows of desktops.
static void everyPair()
{
    for (const int fingers : {3, 4}) {
        for (const int rows : {1, 2}) {
            for (int mask = 0; mask < 16; ++mask) {
                Choices choices;
                for (const Direction direction : directions) {
                    if (mask & (1 << (int(direction) - 1))) {
                        choices.set(direction, Action::VolumeUp);
                    }
                }
                for (const Direction direction : directions) {
                    const bool changed = mask & (1 << (int(direction) - 1));
                    const bool kwinHas = fingers == 4 || rows > 1 || direction == Direction::Left || direction == Direction::Right;
                    Swipe swipe;
                    Recognizer kwin;
                    swipe.begin(fingers, choices, rows);
                    move(swipe, kwin, toward(direction, 300));
                    const Action action = swipe.end();
                    bool ok;
                    if (changed) {
                        ok = action == Action::VolumeUp && (!kwinHas || kwin.sawNothing());
                    } else if (kwinHas) {
                        // All of the hand's way arrives, whatever was held back at first.
                        const Step all = toward(direction, 300);
                        ok = action == Action::Default && kwin.onlySaw(direction) && near(kwin.x, all.dx) && near(kwin.y, all.dy);
                    } else {
                        ok = action == (direction == Direction::Up ? Action::ShowWindows : Action::ShowDesktop);
                    }
                    if (!ok) {
                        std::printf("FAIL %d fingers %s, %d rows, changed set %d\n", fingers, words[int(direction)], rows, mask);
                        ++failures;
                    }

                    // There and back past the start: KWin never sees a direction that is not its own.
                    Swipe back;
                    Recognizer turned;
                    back.begin(fingers, choices, rows);
                    move(back, turned, toward(direction, 60));
                    move(back, turned, toward(direction, -360), 60);
                    back.end();
                    for (const Direction other : directions) {
                        const bool vertical = other == Direction::Up || other == Direction::Down;
                        if ((mask & (1 << (int(other) - 1))) && (fingers == 4 || rows > 1 || !vertical) && turned.seen[int(other)]) {
                            std::printf("FAIL KWin saw %s, %d fingers, %d rows, changed set %d\n", words[int(other)], fingers, rows, mask);
                            ++failures;
                        }
                    }
                }
            }
        }
    }
}

int main()
{
    // Direction from the summed delta: clean up/down, sideways, diagonal, tiny, empty.
    CHECK(directionFromDelta(4, -300) == Direction::Up);
    CHECK(directionFromDelta(-10, 250) == Direction::Down);
    CHECK(directionFromDelta(300, 20) == Direction::Right);
    CHECK(directionFromDelta(-300, -20) == Direction::Left);
    CHECK(directionFromDelta(250, -260) == Direction::None);
    CHECK(directionFromDelta(0, -30) == Direction::None);
    CHECK(directionFromDelta(0, 0) == Direction::None);

    // Words and keys.
    for (const Name &name : actionNames) {
        CHECK(actionFromName(name.word) == name.action);
    }
    CHECK(actionFromName("") == Action::Default);
    CHECK(actionFromName("showwindows") == Action::Default);
    CHECK(actionFromName("SomethingNewer") == Action::Default);
    CHECK(keyName(3, Direction::Up) == "ThreeUp");
    CHECK(keyName(4, Direction::Right) == "FourRight");
    CHECK(keyName(2, Direction::Up).empty());
    CHECK(keyName(3, Direction::None).empty());

    everyPair();

    // Nothing set: every update goes on exactly as it came, also the tiny first ones.
    {
        Swipe swipe;
        swipe.begin(4, Choices(), 1);
        const auto first = swipe.update(0.25, -0.5);
        CHECK(first.pass && first.dx == 0.25 && first.dy == -0.5);
        CHECK(swipe.end() == Action::Default);
    }
    // A choice that says what Nizho ships is no change: KWin keeps it and moves it with the hand.
    {
        Choices choices;
        choices.set(Direction::Left, Action::NextDesktop);
        choices.set(Direction::Up, Action::ShowWindows);
        Swipe swipe;
        swipe.begin(4, choices, 1);
        CHECK(swipe.update(-1, 0).pass);
        CHECK(swipe.end() == Action::Default);
    }
    // Except with two rows, where three fingers up is KWin's way to the row above.
    {
        Choices choices;
        choices.set(Direction::Up, Action::ShowWindows);
        Swipe swipe;
        swipe.begin(3, choices, 2);
        CHECK(!swipe.update(0, -300).pass);
        CHECK(swipe.end() == Action::ShowWindows);
    }
    // Off is a change like any other: KWin sees nothing and nothing happens.
    {
        Choices off;
        for (const Direction direction : directions) {
            off.set(direction, Action::Nothing);
        }
        for (const int fingers : {3, 4}) {
            for (const Direction direction : directions) {
                Swipe swipe;
                Recognizer kwin;
                swipe.begin(fingers, off, 1);
                move(swipe, kwin, toward(direction, 300));
                CHECK(swipe.end() == Action::Nothing);
                CHECK(kwin.sawNothing());
            }
        }
    }

    Choices left;
    left.set(Direction::Left, Action::PreviousApp);
    // Too short, or no clear direction at the lift.
    {
        Swipe swipe;
        swipe.begin(3, left, 1);
        CHECK(!swipe.update(-60, 0).pass);
        CHECK(swipe.end() == Action::Default);
        swipe.begin(3, left, 1);
        CHECK(!swipe.update(-200, 0).pass);
        CHECK(!swipe.update(0, 180).pass);
        CHECK(swipe.end() == Action::Default);
    }
    // Held back until it is clear, then in one piece.
    {
        Swipe swipe;
        swipe.begin(3, left, 1);
        CHECK(!swipe.update(4, 1).pass);
        CHECK(!swipe.update(4, 1).pass);
        const auto all = swipe.update(4, 1);
        CHECK(all.pass && all.dx == 12 && all.dy == 3);
        const auto next = swipe.update(5, 0);
        CHECK(next.pass && near(next.dx, 5) && near(next.dy, 0));
        // It is KWin's until the lift, wherever the hand goes.
        CHECK(swipe.update(0, 400).pass);
        CHECK(swipe.end() == Action::Default);
    }
    // A slant that never gets clear counts after a longer way, an exact diagonal as horizontal.
    {
        Swipe swipe;
        Recognizer kwin;
        swipe.begin(3, left, 1);
        CHECK(!swipe.update(30, 30).pass);
        const auto all = swipe.update(15, 15);
        CHECK(all.pass);
        kwin.update(all.dx, all.dy);
        CHECK(kwin.onlySaw(Direction::Right));
    }
    // Begun to the left, ended on KWin's side: neither of them.
    {
        Swipe swipe;
        Recognizer kwin;
        swipe.begin(3, left, 1);
        move(swipe, kwin, {-50, 0});
        move(swipe, kwin, {400, 0});
        CHECK(swipe.end() == Action::Default);
        CHECK(kwin.sawNothing());
    }
    // Cancelled: nothing, and the next one is a new one.
    {
        Swipe swipe;
        swipe.begin(3, left, 1);
        swipe.update(-300, 0);
        swipe.reset();
        CHECK(swipe.end() == Action::Default);
        swipe.begin(3, left, 1);
        swipe.update(-300, 0);
        CHECK(swipe.end() == Action::PreviousApp);
        // And once only.
        CHECK(swipe.end() == Action::Default);
    }
    // Two quick ones, one each.
    {
        Swipe swipe;
        for (int i = 0; i < 2; ++i) {
            swipe.begin(3, left, 1);
            swipe.update(-300, 0);
            CHECK(swipe.end() == Action::PreviousApp);
        }
    }
    // Another finger comes down without a lift. If either number has a changed direction, the
    // rest of the swipe does nothing; if not, it goes on as KWin has it.
    {
        Swipe swipe;
        swipe.begin(3, left, 1);
        swipe.update(-60, 0);
        swipe.begin(4, Choices(), 1);
        CHECK(!swipe.update(0, -300).pass);
        CHECK(swipe.end() == Action::Default);

        swipe.begin(4, Choices(), 1);
        swipe.update(0, -60);
        swipe.begin(3, left, 1);
        CHECK(!swipe.update(-300, 0).pass);
        CHECK(swipe.end() == Action::Default);

        swipe.begin(3, Choices(), 1);
        swipe.update(0, -60);
        swipe.begin(4, Choices(), 1);
        CHECK(swipe.update(0, -300).pass);
        CHECK(swipe.end() == Action::Default);
    }
    // Updates and an end without a begin, as after the lock screen: passed on, nothing done.
    {
        Swipe swipe;
        CHECK(swipe.update(0, -300).pass);
        CHECK(swipe.end() == Action::Default);
    }
    // Two and five fingers are nobody's.
    for (const int fingers : {2, 5}) {
        Swipe swipe;
        swipe.begin(fingers, left, 1);
        CHECK(swipe.update(-300, 0).pass);
        CHECK(swipe.end() == Action::Default);
    }

    // Every action except Nothing is carried out by a shortcut, or by the plugin itself.
    for (const Name &name : actionNames) {
        const bool own = name.action == Action::Launcher || name.action == Action::NextApp || name.action == Action::PreviousApp
            || name.action == Action::Nothing;
        CHECK(shortcutFor(name.action).name.empty() == own);
        CHECK(shortcutFor(name.action).component.empty() == own);
    }
    CHECK(shortcutFor(Action::Default).name.empty());

    // Next and previous app.
    const std::vector<std::string> apps{"files", "web", "files", "text"};
    CHECK(stepApp<std::string>(apps, "files", 1) == "web");
    CHECK(stepApp<std::string>(apps, "web", 1) == "text");
    CHECK(stepApp<std::string>(apps, "text", 1) == "files");
    CHECK(stepApp<std::string>(apps, "files", -1) == "text");
    CHECK(stepApp<std::string>(apps, "web", -1) == "files");
    CHECK(stepApp<std::string>(apps, "", 1) == "files");
    CHECK(stepApp<std::string>(apps, "", -1) == "text");
    CHECK(stepApp<std::string>({"files", "files"}, "files", 1).empty());
    CHECK(stepApp<std::string>({"files"}, "", 1) == "files");
    CHECK(stepApp<std::string>({}, "", 1).empty());

    if (failures == 0) {
        std::printf("all decision tests passed\n");
    }
    return failures ? 1 : 0;
}
