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

// Direction of a finished swipe from the summed touchpad delta (y grows downwards, as in KWin).
// Nothing if it was too short or not clearly more vertical than horizontal, so a diagonal or
// accidental brush does not fire.
inline Direction directionFromDelta(double dx, double dy, double minDistance = 100.0, double dominance = 2.0)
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

// One swipe, from the fingers going down to the lift.
//
// KWin moves its own gestures with the hand, so it must see the swipe while it happens. It goes
// by the direction it sees first, and an update that has been passed on cannot be taken back.
// So when one of KWin's directions has been given another action, the first few units are held
// back until the direction is clear. Then the swipe has one owner until the lift: KWin, which
// gets what was held in one piece, or this plugin, and KWin sees a swipe that did not move.
// When none of KWin's directions is changed, nothing is ever held back.
class Swipe
{
public:
    // Distance after which a direction is clear when it is twice the other one, and the distance
    // after which the longer one counts anyway. KWin itself decides at 5, on the longer one.
    static constexpr double clearDistance = 10.0;
    static constexpr double longDistance = 40.0;

    struct Update {
        bool pass; // KWin gets this update
        double dx, dy; // with this delta
    };

    void begin(int fingers, const Choices &choices, int rows)
    {
        const bool interrupted = m_state != State::Idle;
        const bool wasGuarded = m_guarded;
        reset();
        m_choices = choices;
        m_fingers = fingers;
        m_rows = rows;
        if (fingers == 3 || fingers == 4) {
            for (const Direction direction : directions) {
                m_guarded |= kwinHas(direction) && !isKWins(direction);
            }
        }
        // The number of fingers changed without a lift. KWin goes on with the gesture it had, so
        // nobody can say what this swipe is any more: it does nothing.
        if (interrupted && (m_guarded || wasGuarded)) {
            m_guarded = true;
            m_state = State::Dropped;
            return;
        }
        m_state = m_guarded ? State::Undecided : State::Watched;
    }

    Update update(double dx, double dy)
    {
        m_x += dx;
        m_y += dy;
        switch (m_state) {
        case State::Idle:
        case State::Watched:
            return {true, dx, dy};
        case State::Undecided: {
            const Direction direction = clearDirection();
            if (direction == Direction::None) {
                return {false, 0, 0};
            }
            if (!isKWins(direction)) {
                m_state = State::Ours;
                return {false, 0, 0};
            }
            m_state = State::KWins;
            m_given = direction;
            return pass();
        }
        case State::KWins:
            return pass();
        default:
            return {false, 0, 0};
        }
    }

    // The lift. What the plugin has to do now; Default and Nothing both mean nothing at all.
    Action end()
    {
        Action action = Action::Default;
        if (m_state == State::Watched || m_state == State::Ours) {
            const Direction direction = directionFromDelta(m_x, m_y);
            if ((m_fingers == 3 || m_fingers == 4) && direction != Direction::None && !isKWins(direction)) {
                action = m_choices.at(direction);
                if (action == Action::Default) {
                    action = shippedAction(m_fingers, direction, m_rows);
                }
            }
        }
        reset();
        return action;
    }

    // Cancelled, or the lift was not seen because the screen was locked in the middle.
    void reset()
    {
        *this = Swipe();
    }

private:
    enum class State {
        Idle, // no swipe
        Watched, // nothing of KWin's is changed: KWin gets everything
        Undecided, // held back, the direction is not clear yet
        KWins,
        Ours,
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

    Direction clearDirection() const
    {
        const Direction clear = directionFromDelta(m_x, m_y, clearDistance);
        const double ax = std::abs(m_x);
        const double ay = std::abs(m_y);
        if (clear != Direction::None || std::max(ax, ay) < longDistance) {
            return clear;
        }
        if (ax >= ay) { // KWin calls an exact diagonal horizontal too
            return m_x < 0 ? Direction::Left : Direction::Right;
        }
        return m_y < 0 ? Direction::Up : Direction::Down;
    }

    // KWin turns round when the hand goes back past the start. Where the other direction is not
    // KWin's any more, it is held just before that point.
    Update pass()
    {
        constexpr double least = 0.01;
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
        const Update update{true, x - m_passedX, y - m_passedY};
        m_passedX = x;
        m_passedY = y;
        return update;
    }

    State m_state = State::Idle;
    Choices m_choices;
    int m_fingers = 0;
    int m_rows = 1;
    bool m_guarded = false;
    Direction m_given = Direction::None;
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
