#include "decision.h"

#include <cstdio>
#include <string>

using namespace NizhoGestures;

static int failures = 0;
#define CHECK(cond) do { if (!(cond)) { std::printf("FAIL line %d: %s\n", __LINE__, #cond); ++failures; } } while (0)

// KWin's side of a swipe, after GestureRecognizer::updateSwipeGesture in 6.8.4: the axis is fixed
// at 5 units, the direction is the sign of the sum on that axis. Keeps every direction it saw.
struct Recognizer {
    int fingers = 0;
    int restarts = 0;
    double x = 0, y = 0;
    int axis = 0;
    bool seen[5] = {};
    Action action = Action::Default; // what the plugin was told to do, and how often
    int actions = 0;
    double hand = 0, actedAt = -1; // how far the hand was

    void apply(const Swipe::Update &update)
    {
        if (update.restart) {
            const int before = restarts;
            const Recognizer old = *this;
            *this = Recognizer();
            fingers = update.restart;
            restarts = before + 1;
            action = old.action;
            actions = old.actions;
            hand = old.hand;
            actedAt = old.actedAt;
        }
        if (update.action != Action::Default) {
            action = update.action;
            actedAt = hand;
            ++actions;
        }
        if (!update.pass) {
            return;
        }
        x += update.dx;
        y += update.dy;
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
    double way() const
    {
        return std::max(std::abs(x), std::abs(y));
    }
};

// What OverviewEffect in 6.8.4 comes to after a whole swipe with four fingers.
static View overviewAfter(View from, Direction four)
{
    if (four == Direction::Up) {
        return from == View::Closed ? View::Windows : from == View::Windows ? View::Grid : View::Closed;
    }
    return from == View::Closed ? View::Grid : from == View::Grid ? View::Windows : View::Closed;
}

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

static Recognizer start(Swipe &swipe, int fingers, const Choices &choices, int rows = 1)
{
    Recognizer kwin;
    kwin.fingers = fingers;
    swipe.end(); // the one before
    swipe.begin(fingers, choices, rows);
    return kwin;
}

static void move(Swipe &swipe, Recognizer &kwin, Step way, int steps = 30, View view = View::Closed)
{
    for (int i = 0; i < steps; ++i) {
        kwin.hand += std::hypot(way.dx, way.dy) / steps;
        kwin.apply(swipe.update(way.dx / steps, way.dy / steps, [view] {
            return view;
        }));
    }
}

static bool near(double a, double b)
{
    return std::abs(a - b) < 0.02;
}

static const char *const words[] = {"none", "up", "down", "left", "right"};

// Every direction swiped with every one of the sixteen sets of changed directions, for three and
// four fingers, with one and with two rows of desktops, and whatever the overview shows.
static void everyPair()
{
    for (const int fingers : {3, 4}) {
        for (const int rows : {1, 2}) {
            for (const View view : {View::Closed, View::Windows, View::Grid, View::Missing}) {
                for (const Action other : {Action::VolumeUp, Action::ShowDesktop, Action::ShowWindows, Action::DesktopGrid, Action::Nothing}) {
                    for (int mask = 0; mask < 16; ++mask) {
                        Choices choices;
                        for (const Direction direction : directions) {
                            if (mask & (1 << (int(direction) - 1))) {
                                choices.set(direction, other);
                            }
                        }
                        for (const Direction direction : directions) {
                            const bool changed = mask & (1 << (int(direction) - 1));
                            const bool kwinHas = fingers == 4 || rows > 1 || direction == Direction::Left || direction == Direction::Right;
                            const Action action = changed ? other : shippedAction(fingers, direction, rows);
                            const bool kwins = kwinHas && action == shippedAction(fingers, direction, rows);
                            const Direction way = kwins ? direction : wayInKWin(action, view);
                            Swipe swipe;
                            Recognizer kwin = start(swipe, fingers, choices, rows);
                            move(swipe, kwin, toward(direction, 300), 300, view);
                            swipe.end();
                            bool ok;
                            if (way != Direction::None) {
                                // All of the hand's way arrives, whatever was held back at first.
                                ok = kwin.actions == 0 && kwin.onlySaw(way) && near(kwin.way(), 300) && kwin.fingers == (kwins ? fingers : 4);
                            } else {
                                // Once, and long before the lift.
                                ok = kwin.actions == 1 && kwin.action == action && kwin.actedAt <= 17 && kwin.actedAt >= 15.9 && (!kwinHas || kwin.sawNothing());
                            }
                            if (!ok) {
                                std::printf("FAIL %d fingers %s, %d rows, view %d, action %d on set %d\n", fingers, words[int(direction)], rows, int(view), int(other), mask);
                                ++failures;
                            }

                            // There and back past the start: KWin never sees a direction that is not its own,
                            // and nothing else happens.
                            Swipe back;
                            Recognizer turned = start(back, fingers, choices, rows);
                            move(back, turned, toward(direction, 60), 60, view);
                            const Recognizer there = turned;
                            move(back, turned, toward(direction, -360), 360, view);
                            back.end();
                            for (const Direction seen : directions) {
                                const bool vertical = seen == Direction::Up || seen == Direction::Down;
                                const bool has = fingers == 4 || rows > 1 || !vertical;
                                if (kwins && turned.seen[int(seen)] && has && (mask & (1 << (int(seen) - 1))) && other != shippedAction(fingers, seen, rows)) {
                                    std::printf("FAIL KWin saw %s, %d fingers, %d rows, set %d\n", words[int(seen)], fingers, rows, mask);
                                    ++failures;
                                }
                            }
                            if (!kwins && (turned.actions != there.actions || (way != Direction::None && !(turned.onlySaw(way) && turned.way() < 0.02)))) {
                                std::printf("FAIL pulled back %s, %d fingers, %d rows, view %d, action %d on set %d\n", words[int(direction)], fingers, rows, int(view), int(other), mask);
                                ++failures;
                            }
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
    CHECK(directionFromDelta(4, -300, 100) == Direction::Up);
    CHECK(directionFromDelta(-10, 250, 100) == Direction::Down);
    CHECK(directionFromDelta(300, 20, 100) == Direction::Right);
    CHECK(directionFromDelta(-300, -20, 100) == Direction::Left);
    CHECK(directionFromDelta(250, -260, 100) == Direction::None);
    CHECK(directionFromDelta(0, -30, 100) == Direction::None);
    CHECK(directionFromDelta(0, 0, 5) == Direction::None);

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

    // The way KWin is told of leads to what the action wants, from everything the overview can show.
    for (const View view : {View::Closed, View::Windows, View::Grid}) {
        CHECK(overviewAfter(view, wayInKWin(Action::ShowWindows, view)) == (view == View::Windows ? View::Closed : View::Windows));
        CHECK(overviewAfter(view, wayInKWin(Action::DesktopGrid, view)) == (view == View::Grid ? View::Closed : View::Grid));
        if (view != View::Closed) {
            CHECK(overviewAfter(view, wayInKWin(Action::ShowDesktop, view)) == View::Closed);
        }
        for (const Name &name : actionNames) {
            const bool moves = name.action == Action::ShowWindows || name.action == Action::DesktopGrid || (name.action == Action::ShowDesktop && view != View::Closed);
            CHECK((wayInKWin(name.action, view) != Direction::None) == moves);
            CHECK(wayInKWin(name.action, View::Missing) == Direction::None);
        }
    }

    everyPair();

    const auto closed = [] {
        return View::Closed;
    };
    const auto windows = [] {
        return View::Windows;
    };

    // Four fingers with nothing set: every update goes on exactly as it came, also the tiny first ones.
    {
        Swipe swipe;
        swipe.begin(4, Choices(), 1);
        const auto first = swipe.update(0.25, -0.5, closed);
        CHECK(first.pass && first.dx == 0.25 && first.dy == -0.5 && !first.restart);
    }
    // Three fingers with nothing set: to the side KWin gets everything as it comes too.
    {
        Swipe swipe;
        Recognizer kwin = start(swipe, 3, Choices());
        for (int i = 1; i <= 300; ++i) {
            move(swipe, kwin, {-1, 0.1}, 1);
            CHECK(near(kwin.x, -i));
        }
        CHECK(kwin.restarts == 0 && kwin.fingers == 3 && kwin.onlySaw(Direction::Left));
    }
    // Up: from 5 units on it is KWin's swipe with four fingers, and the hand can pull it back.
    {
        Swipe swipe;
        Recognizer kwin = start(swipe, 3, Choices());
        move(swipe, kwin, {0, -4}, 4);
        CHECK(kwin.fingers == 3 && kwin.restarts == 0);
        move(swipe, kwin, {0, -1}, 1);
        CHECK(kwin.fingers == 4 && kwin.restarts == 1 && near(kwin.y, -5) && near(kwin.x, 0));
        move(swipe, kwin, {30, -95}, 50);
        CHECK(near(kwin.y, -100) && near(kwin.x, 0));
        move(swipe, kwin, {0, 80}, 40);
        CHECK(near(kwin.y, -20));
        // Past the start it stays closed: the grid does not open, and the desktop is not shown.
        move(swipe, kwin, {0, 300}, 100);
        CHECK(near(kwin.y, 0) && kwin.y < 0 && kwin.actions == 0 && kwin.restarts == 1);
        move(swipe, kwin, {0, -380}, 190);
        CHECK(near(kwin.y, -100));
    }
    // Down shows the desktop at 16 units, once. With the overview open it closes that instead.
    {
        Swipe swipe;
        Recognizer kwin = start(swipe, 3, Choices());
        move(swipe, kwin, {0, 15}, 15);
        CHECK(kwin.actions == 0);
        move(swipe, kwin, {0, 1}, 1);
        CHECK(kwin.actions == 1 && kwin.action == Action::ShowDesktop);
        move(swipe, kwin, {0, 400}, 100);
        move(swipe, kwin, {0, -400}, 100);
        CHECK(kwin.actions == 1 && kwin.sawNothing());
        swipe.end();

        kwin = start(swipe, 3, Choices());
        move(swipe, kwin, {0, 120}, 60, View::Windows);
        CHECK(kwin.actions == 0 && kwin.fingers == 4 && kwin.onlySaw(Direction::Down) && near(kwin.y, 120));
        swipe.end();
        kwin = start(swipe, 3, Choices());
        move(swipe, kwin, {0, 120}, 60, View::Grid);
        CHECK(kwin.actions == 0 && kwin.fingers == 4 && kwin.onlySaw(Direction::Up) && near(kwin.y, -120));
    }
    // One long flick in a single update.
    {
        Swipe swipe;
        Recognizer kwin = start(swipe, 3, Choices());
        move(swipe, kwin, {10, -400}, 1);
        CHECK(kwin.fingers == 4 && kwin.onlySaw(Direction::Up) && near(kwin.y, -400));
        kwin = start(swipe, 3, Choices());
        move(swipe, kwin, {0, 400}, 1);
        CHECK(kwin.actions == 1);
    }
    // Fingers that slip a little the wrong way while they come down do not lose the swipe.
    {
        Swipe swipe;
        Recognizer kwin = start(swipe, 3, Choices());
        move(swipe, kwin, {0, -7}, 7);
        CHECK(kwin.fingers == 4);
        move(swipe, kwin, {0, 100}, 50);
        CHECK(kwin.actions == 1 && kwin.action == Action::ShowDesktop && kwin.sawNothing());
        // Really pulled up first: that was the swipe.
        kwin = start(swipe, 3, Choices());
        move(swipe, kwin, {0, -30}, 30);
        move(swipe, kwin, {0, 200}, 100);
        CHECK(kwin.actions == 0 && near(kwin.y, 0));
    }
    // A choice that says what Nizho ships is no change: KWin keeps it and moves it with the hand.
    {
        Choices choices;
        choices.set(Direction::Left, Action::NextDesktop);
        choices.set(Direction::Up, Action::ShowWindows);
        Swipe swipe;
        swipe.begin(4, choices, 1);
        CHECK(swipe.update(-1, 0, closed).pass);
    }
    // Except with two rows, where three fingers up is KWin's way to the row above.
    {
        Choices choices;
        choices.set(Direction::Up, Action::ShowWindows);
        Swipe swipe;
        const auto update = (swipe.begin(3, choices, 2), swipe.update(0, -300, closed));
        CHECK(update.restart == 4 && update.pass && update.dy == -300 && update.moves == Direction::Up);
    }

    Choices left;
    left.set(Direction::Left, Action::PreviousApp);
    // Too short, or no clear direction.
    {
        Swipe swipe;
        Recognizer kwin = start(swipe, 3, left);
        move(swipe, kwin, {-15, 0}, 15);
        CHECK(kwin.actions == 0 && kwin.sawNothing());
        swipe.end();
        kwin = start(swipe, 3, left);
        move(swipe, kwin, {-30, 28}, 30);
        CHECK(kwin.actions == 0 && kwin.sawNothing());
    }
    // Held back until it is clear, then in one piece.
    {
        Swipe swipe;
        swipe.begin(3, left, 1);
        CHECK(!swipe.update(2, 0.5, closed).pass);
        CHECK(!swipe.update(2, 0.5, closed).pass);
        const auto all = swipe.update(2, 0.5, closed);
        CHECK(all.pass && all.dx == 6 && all.dy == 1.5 && !all.restart);
        const auto next = swipe.update(5, 0, closed);
        CHECK(next.pass && near(next.dx, 5) && near(next.dy, 0));
        // It is KWin's until the lift, wherever the hand goes.
        CHECK(swipe.update(0, 400, closed).pass);
    }
    // A slant that never gets clear counts after a longer way, an exact diagonal as horizontal.
    {
        Swipe swipe;
        Recognizer kwin = start(swipe, 3, left);
        move(swipe, kwin, {14, 14}, 14);
        CHECK(kwin.sawNothing());
        move(swipe, kwin, {2, 2}, 2);
        CHECK(kwin.onlySaw(Direction::Right));
        // Up, a little more than to the side: KWin has moved the desktops until then, and lets go of them.
        kwin = start(swipe, 3, Choices());
        move(swipe, kwin, {6, -5}, 6);
        CHECK(kwin.fingers == 3 && kwin.seen[int(Direction::Right)]);
        move(swipe, kwin, {4, -30}, 30);
        CHECK(kwin.fingers == 4 && kwin.onlySaw(Direction::Up) && near(kwin.y, -35));
    }
    // Begun to the left, ended on KWin's side: only what was begun.
    {
        Swipe swipe;
        Recognizer kwin = start(swipe, 3, left);
        move(swipe, kwin, {-50, 0});
        move(swipe, kwin, {400, 0});
        CHECK(kwin.actions == 1 && kwin.action == Action::PreviousApp && kwin.sawNothing());
    }
    // Cancelled: what moved with the hand goes back to where it was, and the next one is a new one.
    {
        Swipe swipe;
        Recognizer kwin = start(swipe, 3, Choices());
        move(swipe, kwin, {0, -150}, 30);
        kwin.apply(swipe.cancel());
        CHECK(near(kwin.y, 0) && kwin.y < 0 && kwin.onlySaw(Direction::Up) && swipe.isOver());
        kwin = start(swipe, 3, Choices());
        move(swipe, kwin, {0, 150}, 30, View::Windows);
        kwin.apply(swipe.cancel());
        CHECK(near(kwin.y, 0) && kwin.y > 0 && kwin.onlySaw(Direction::Down));
        // Before the direction is clear, and to the side, KWin does what it always does.
        kwin = start(swipe, 3, Choices());
        move(swipe, kwin, {0, -3}, 3);
        CHECK(!swipe.cancel().pass);
        kwin = start(swipe, 3, Choices());
        move(swipe, kwin, {-150, 0}, 30);
        CHECK(!swipe.cancel().pass);
        kwin = start(swipe, 3, left);
        move(swipe, kwin, {-12, 0}, 12);
        CHECK(!swipe.cancel().pass && kwin.actions == 0);
        CHECK(!swipe.cancel().pass);
    }
    // Two quick ones, one each.
    {
        Swipe swipe;
        for (int i = 0; i < 2; ++i) {
            swipe.begin(3, left, 1);
            CHECK(swipe.update(-300, 0, closed).action == Action::PreviousApp);
            CHECK(swipe.update(-300, 0, closed).action == Action::Default);
            swipe.end();
        }
    }
    // Another finger comes down without a lift. If this plugin had a hand in it, or would have now,
    // the rest of the swipe does nothing; if not, it goes on as KWin has it.
    {
        Swipe swipe;
        swipe.begin(3, left, 1);
        swipe.update(-10, 0, closed);
        swipe.begin(4, Choices(), 1);
        CHECK(!swipe.update(0, -300, closed).pass);
        swipe.end();

        swipe.begin(4, Choices(), 1);
        swipe.update(0, -60, closed);
        swipe.begin(3, left, 1);
        const auto after = swipe.update(-300, 0, closed);
        CHECK(!after.pass && after.action == Action::Default);
        swipe.end();

        swipe.begin(3, Choices(), 1);
        swipe.update(0, -60, closed);
        swipe.begin(4, Choices(), 1);
        CHECK(!swipe.update(0, -300, windows).pass);
        swipe.end();

        swipe.begin(3, Choices(), 1);
        swipe.update(-60, 0, closed);
        swipe.begin(4, Choices(), 1);
        CHECK(swipe.update(-30, 0, closed).pass);
        swipe.end();
    }
    // Updates without a begin, as after the lock screen: passed on, nothing done.
    {
        Swipe swipe;
        const auto update = swipe.update(0, -300, closed);
        CHECK(update.pass && !update.restart && update.action == Action::Default);
    }
    // Two and five fingers are nobody's.
    for (const int fingers : {2, 5}) {
        Swipe swipe;
        swipe.begin(fingers, left, 1);
        const auto update = swipe.update(-300, 0, closed);
        CHECK(update.pass && !update.restart && update.action == Action::Default);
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
