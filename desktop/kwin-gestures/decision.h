// What a touchpad swipe asks for, and who carries it out. Pure, so it can be tested without KWin.
#pragma once

#include <algorithm>
#include <array>
#include <cmath>
#include <cstddef>
#include <string_view>
#include <vector>

namespace NizhoGestures {

enum class Direction { None, Up, Down, Left, Right };

// Default is not a choice of its own: it stands for "nothing set, as Nizho ships it".
enum class Action {
    Default,
    Nothing,
    ShowWindows,
    ShowDesktop,
    Maximise,
    Minimise,
    DesktopGrid,
    NextDesktop,
    PreviousDesktop,
    NextApp,
    PreviousApp,
    Launcher,
    VolumeUp,
    VolumeDown,
    PlayPause,
    NextTrack,
    PreviousTrack,
};

// The words of kwinrc, group [NizhoGestures]. Settings writes the same ones
// (nizho-shell/nizho-shell-common/src/gestures.rs, which has a test that reads this list).
struct Name {
    std::string_view word;
    Action action;
};
inline constexpr std::array<Name, 16> actionNames{{
    {"ShowWindows", Action::ShowWindows},
    {"ShowDesktop", Action::ShowDesktop},
    {"Maximise", Action::Maximise},
    {"Minimise", Action::Minimise},
    {"DesktopGrid", Action::DesktopGrid},
    {"NextDesktop", Action::NextDesktop},
    {"PreviousDesktop", Action::PreviousDesktop},
    {"NextApp", Action::NextApp},
    {"PreviousApp", Action::PreviousApp},
    {"Launcher", Action::Launcher},
    {"VolumeUp", Action::VolumeUp},
    {"VolumeDown", Action::VolumeDown},
    {"PlayPause", Action::PlayPause},
    {"NextTrack", Action::NextTrack},
    {"PreviousTrack", Action::PreviousTrack},
    {"Nothing", Action::Nothing},
}};

// A word this version does not know counts as not set.
inline Action actionFromName(std::string_view word)
{
    for (const Name &name : actionNames) {
        if (name.word == word) {
            return name.action;
        }
    }
    return Action::Default;
}

inline constexpr std::array<Direction, 4> directions{Direction::Up, Direction::Down, Direction::Left, Direction::Right};

// The key of a swipe in kwinrc, for example ThreeUp. Empty for a swipe that has none.
inline std::string_view keyName(int fingers, Direction direction)
{
    static constexpr std::array<std::array<std::string_view, 4>, 2> keys{{
        {"ThreeUp", "ThreeDown", "ThreeLeft", "ThreeRight"},
        {"FourUp", "FourDown", "FourLeft", "FourRight"},
    }};
    if ((fingers != 3 && fingers != 4) || direction == Direction::None) {
        return {};
    }
    return keys[fingers - 3][std::size_t(direction) - 1];
}

// What the swipe does when nothing is set. With more than one row of desktops KWin uses three
// fingers up and down to change the row; there is no word for that, so it stays Default.
inline Action shippedAction(int fingers, Direction direction, int rows)
{
    if (fingers == 3 && rows > 1 && (direction == Direction::Up || direction == Direction::Down)) {
        return Action::Default;
    }
    switch (direction) {
    case Direction::Up:
        return Action::ShowWindows;
    case Direction::Down:
        return fingers == 3 ? Action::ShowDesktop : Action::DesktopGrid;
    case Direction::Left:
        return Action::NextDesktop;
    case Direction::Right:
        return Action::PreviousDesktop;
    default:
        return Action::Default;
    }
}

// The choices for one number of fingers.
class Choices
{
public:
    Action at(Direction direction) const
    {
        return direction == Direction::None ? Action::Default : m_set[std::size_t(direction) - 1];
    }
    void set(Direction direction, Action action)
    {
        if (direction != Direction::None) {
            m_set[std::size_t(direction) - 1] = action;
        }
    }

private:
    std::array<Action, 4> m_set{}; // Action::Default
};

// Direction of the summed touchpad delta (y grows downwards, as in KWin). Nothing while it is too
// short or not clearly more vertical than horizontal.
inline Direction directionFromDelta(double dx, double dy, double minDistance, double dominance = 2.0)
{
    const double ax = std::abs(dx);
    const double ay = std::abs(dy);
    if (ay >= ax * dominance && ay >= minDistance) {
        return dy < 0 ? Direction::Up : Direction::Down;
    }
    if (ax >= ay * dominance && ax >= minDistance) {
        return dx < 0 ? Direction::Left : Direction::Right;
    }
    return Direction::None;
}

// What KWin's overview shows when a swipe begins to move. Missing: it is not loaded.
enum class View { Missing, Closed, Windows, Grid };

// The way KWin's own gesture with four fingers goes from there to what the action wants, so that
// KWin can move it with the hand (OverviewEffect in 6.8.4): up opens the windows, then the grid,
// then closes; down opens the grid, then the windows, then closes. None: KWin has no such gesture.
inline Direction wayInKWin(Action action, View view)
{
    if (view == View::Missing) {
        return Direction::None;
    }
    switch (action) {
    case Action::ShowWindows:
        return view == View::Closed ? Direction::Up : Direction::Down;
    case Action::DesktopGrid:
        return view == View::Closed ? Direction::Down : Direction::Up;
    case Action::ShowDesktop: // closes what covers it first
        return view == View::Closed ? Direction::None : view == View::Windows ? Direction::Down : Direction::Up;
    default:
        return Direction::None;
    }
}

// One swipe, from the fingers going down to the lift. As soon as its direction is clear it has one
// owner until the lift:
//   KWin, when the swipe is one of its own. It gets every bit of the hand's way.
//   KWin too, when the action is one it can move with the hand: it is told of a swipe with four
//   fingers the way that does it, whatever the fingers do. It opens, closes, and turns back with them.
//   This plugin, for everything else. The action happens at once and once, and KWin sees no more.
//
// KWin goes by the direction it sees first, and an update that was passed on cannot be taken back.
// So when one of KWin's directions has been given another action, the first few units are held back
// until the direction is clear; KWin gets them in one piece. Otherwise nothing is held back.
class Swipe
{
public:
    // What moves with the hand can be pulled back, so it is decided as early as KWin does it (5),
    // when one way is twice the other, or later on the longer one. What happens once needs more.
    static constexpr double nearDistance = 5.0;
    static constexpr double nearSlanted = 15.0;
    static constexpr double onceDistance = 16.0;
    static constexpr double onceSlanted = 40.0;
    // Fingers that come down may slip a little the wrong way. That much does not decide a swipe
    // that then goes the other way.
    static constexpr double slip = 10.0;

    struct Update {
        int restart = 0; // first KWin forgets this swipe, then one with that many fingers begins
        bool pass = false; // KWin gets an update
        double dx = 0, dy = 0; // with this delta
        Action action = Action::Default; // to be done now
        Direction moves = Direction::None; // from here on KWin moves it with the hand, this way
    };

    void begin(int fingers, const Choices &choices, int rows)
    {
        const bool interrupted = m_state != State::Idle;
        const bool wasTaken = m_guarded || m_state == State::Hand || m_state == State::Done || m_state == State::Dropped;
        reset();
        m_choices = choices;
        m_fingers = m_kwinFingers = fingers;
        m_rows = rows;
        bool ours = false;
        if (fingers == 3 || fingers == 4) {
            for (const Direction direction : directions) {
                m_guarded |= kwinHas(direction) && !isKWins(direction);
                ours |= !isKWins(direction);
            }
        }
        // The number of fingers changed without a lift. KWin goes on with the gesture it had, so
        // nobody can say what this swipe is any more: it does nothing.
        if (interrupted && (m_guarded || wasTaken)) {
            m_state = State::Dropped;
            return;
        }
        m_state = ours ? State::Undecided : State::Watched;
    }

    // `view` says what the overview shows. It is asked only when the direction gets clear.
    template<typename AskView>
    Update update(double dx, double dy, const AskView &view)
    {
        m_x += dx;
        m_y += dy;
        switch (m_state) {
        case State::Idle:
        case State::Watched:
            return {0, true, dx, dy};
        case State::Undecided:
            return decide(view);
        case State::KWins:
        case State::Hand:
            m_furthest = std::max(m_furthest, along());
            if (m_furthest < slip && along() <= -onceDistance && !(m_state == State::KWins && isKWins(opposite(m_given)))) {
                return decide(view);
            }
            return m_state == State::KWins ? giveKWins() : giveHand();
        default:
            return {};
        }
    }

    // The lift. Everything has happened by now, or was too short to happen.
    void end()
    {
        reset();
    }

    // KWin keeps what has been opened a tenth of the way, also when the swipe is cancelled.
    // Cancelled means it did not happen, so what moved with the hand goes back first.
    Update cancel()
    {
        Update back;
        if (m_state == State::Hand) {
            back = give(0, m_way == Direction::Up ? -least : least);
        }
        reset();
        return back;
    }

    bool isOver() const
    {
        return m_state == State::Idle;
    }

    void reset()
    {
        *this = Swipe();
    }

private:
    enum class State {
        Idle, // no swipe
        Watched, // every direction is KWin's
        Undecided, // the direction is not clear yet
        KWins,
        Hand, // KWin moves our action with the hand
        Done, // our action has happened
        Dropped,
    };

    // KWin has a gesture of its own there.
    bool kwinHas(Direction direction) const
    {
        const bool vertical = direction == Direction::Up || direction == Direction::Down;
        return m_fingers == 4 || !vertical || m_rows > 1;
    }

    // And it is the one that should happen.
    bool isKWins(Direction direction) const
    {
        const Action chosen = m_choices.at(direction);
        return kwinHas(direction) && (chosen == Action::Default || chosen == shippedAction(m_fingers, direction, m_rows));
    }

    Action actionOf(Direction direction) const
    {
        const Action chosen = m_choices.at(direction);
        return chosen == Action::Default ? shippedAction(m_fingers, direction, m_rows) : chosen;
    }

    static Direction opposite(Direction direction)
    {
        switch (direction) {
        case Direction::Up:
            return Direction::Down;
        case Direction::Down:
            return Direction::Up;
        case Direction::Left:
            return Direction::Right;
        case Direction::Right:
            return Direction::Left;
        default:
            return Direction::None;
        }
    }

    // How far the hand is from the start, in the direction the swipe has.
    double along() const
    {
        switch (m_given) {
        case Direction::Up:
            return -m_y;
        case Direction::Down:
            return m_y;
        case Direction::Left:
            return -m_x;
        case Direction::Right:
            return m_x;
        default:
            return 0;
        }
    }

    Direction clearDirection(double distance, double slanted) const
    {
        const Direction clear = directionFromDelta(m_x, m_y, distance);
        if (clear != Direction::None || std::max(std::abs(m_x), std::abs(m_y)) < slanted) {
            return clear;
        }
        if (std::abs(m_x) >= std::abs(m_y)) { // KWin calls an exact diagonal horizontal too
            return m_x < 0 ? Direction::Left : Direction::Right;
        }
        return m_y < 0 ? Direction::Up : Direction::Down;
    }

    template<typename AskView>
    Update decide(const AskView &ask)
    {
        Direction direction = clearDirection(nearDistance, nearSlanted);
        const View view = direction == Direction::None ? View::Missing : ask();
        const auto withHand = [&](Direction direction) {
            return isKWins(direction) || wayInKWin(actionOf(direction), view) != Direction::None;
        };
        if (direction != Direction::None && !withHand(direction)) {
            direction = clearDirection(onceDistance, onceSlanted);
        }
        if (direction == Direction::None) {
            if (m_state != State::Undecided || m_guarded) {
                return {};
            }
            return give(m_x, m_y);
        }
        m_given = direction;
        m_furthest = std::max(0.0, along());
        if (isKWins(direction)) {
            m_state = State::KWins;
            const int restart = startAgain(m_fingers);
            Update update = giveKWins();
            update.restart = restart;
            return update;
        }
        m_way = wayInKWin(actionOf(direction), view);
        if (m_way != Direction::None) {
            m_state = State::Hand;
            const int restart = startAgain(4);
            Update update = giveHand();
            update.restart = restart;
            update.moves = m_way;
            return update;
        }
        m_state = State::Done;
        Update update;
        update.restart = startAgain(m_fingers);
        update.action = actionOf(direction);
        return update;
    }

    // KWin has to start again when it took this for another number of fingers, or for another swipe.
    // While nothing is held back, its own way has been the right one so far.
    int startAgain(int fingers)
    {
        const bool same = fingers == m_kwinFingers && (m_state == State::KWins && !m_guarded);
        if (same || (fingers == m_kwinFingers && m_passedX == 0 && m_passedY == 0)) {
            return 0;
        }
        m_kwinFingers = fingers;
        m_passedX = m_passedY = 0;
        return fingers;
    }

    Update give(double x, double y)
    {
        Update update;
        update.pass = true;
        update.dx = x - m_passedX;
        update.dy = y - m_passedY;
        m_passedX = x;
        m_passedY = y;
        return update;
    }

    // KWin turns round when the hand goes back past the start. Where the other direction is not
    // KWin's any more, it is held just before that point.
    Update giveKWins()
    {
        double x = m_x;
        double y = m_y;
        if (m_given == Direction::Left && !isKWins(Direction::Right)) {
            x = std::min(x, -least);
        } else if (m_given == Direction::Right && !isKWins(Direction::Left)) {
            x = std::max(x, least);
        } else if (m_given == Direction::Up && !isKWins(Direction::Down)) {
            y = std::min(y, -least);
        } else if (m_given == Direction::Down && !isKWins(Direction::Up)) {
            y = std::max(y, least);
        }
        return give(x, y);
    }

    // As far as the hand has gone, never past the start.
    Update giveHand()
    {
        const double way = std::max(along(), least);
        return give(0, m_way == Direction::Up ? -way : way);
    }

    static constexpr double least = 0.01;

    State m_state = State::Idle;
    Choices m_choices;
    int m_fingers = 0;
    int m_kwinFingers = 0;
    int m_rows = 1;
    bool m_guarded = false;
    Direction m_given = Direction::None; // where the fingers go
    Direction m_way = Direction::None; // and what KWin is told
    double m_furthest = 0;
    double m_x = 0, m_y = 0;
    double m_passedX = 0, m_passedY = 0;
};

// A shortcut of the desktop, as registered with kglobalaccel. Empty when the action is not one.
struct Shortcut {
    std::string_view component;
    std::string_view name;
};
inline Shortcut shortcutFor(Action action)
{
    switch (action) {
    case Action::ShowWindows:
        return {"kwin", "Overview"};
    case Action::ShowDesktop:
        return {"kwin", "Nizho Show Desktop"};
    case Action::Maximise:
        return {"kwin", "Window Maximize"};
    case Action::Minimise:
        return {"kwin", "Window Minimize"};
    case Action::DesktopGrid:
        return {"kwin", "Grid View"};
    case Action::NextDesktop:
        return {"kwin", "Switch One Desktop to the Right"};
    case Action::PreviousDesktop:
        return {"kwin", "Switch One Desktop to the Left"};
    case Action::VolumeUp:
        return {"kmix", "increase_volume"};
    case Action::VolumeDown:
        return {"kmix", "decrease_volume"};
    case Action::PlayPause:
        return {"mediacontrol", "playpausemedia"};
    case Action::NextTrack:
        return {"mediacontrol", "nextmedia"};
    case Action::PreviousTrack:
        return {"mediacontrol", "previousmedia"};
    default:
        return {};
    }
}

// Actions on the window in use. They make no sense while the overview covers the windows.
inline bool needsWindow(Action action)
{
    return action == Action::Maximise || action == Action::Minimise || action == Action::NextApp || action == Action::PreviousApp;
}

// The app that is `step` further on. `apps` has one entry for each open window, oldest window
// first; an app keeps the place of its oldest window, so the order stays while you swipe through
// it and "previous" goes back to where "next" came from. After the last one comes the first.
// `current` may be missing (the desktop itself is in use). Empty when there is nowhere to go.
template<typename String>
String stepApp(const std::vector<String> &apps, const String &current, int step)
{
    std::vector<String> order;
    for (const String &app : apps) {
        if (std::find(order.begin(), order.end(), app) == order.end()) {
            order.push_back(app);
        }
    }
    const auto here = std::find(order.begin(), order.end(), current);
    if (order.empty() || (here != order.end() && order.size() == 1)) {
        return String();
    }
    if (here == order.end()) {
        return step > 0 ? order.front() : order.back();
    }
    const int count = int(order.size());
    return order[(int(here - order.begin()) + step % count + count) % count];
}

} // namespace NizhoGestures
