// When a pointer at the top edge counts as a push for Crest. Pure, so it can be tested without KWin.
#pragma once

namespace NizhoCrestEdge {

// Half the width of the place where Crest's tab comes down (tabHalfW in the look), in logical px.
inline constexpr double HalfWidth = 150;
// How long the pointer must stay there. KWin's own edges react after 75 ms, which is too short for
// people who throw the pointer up to reach a browser tab.
inline constexpr int HoldMs = 150;
// How close to the top the pointer must be before Plasma's own reveal edge is looked at again. KWin
// starts to look at an edge a third of an inch away (cornerOffset()).
inline constexpr double NearPx = 64;
// The strip at the very top that counts as against the edge.
inline constexpr double EdgePx = 3;
// Until the pointer is this far from the edge, it is still the same visit. KWin's own edges push the
// pointer back by a pixel, and a hand is never quite still.
inline constexpr double AwayPx = 8;

struct Screen {
    double x = 0, y = 0, width = 0;
};

inline bool nearTop(const Screen &s, double y)
{
    return y >= s.y && y < s.y + NearPx;
}

enum class Where { Away, Near, Edge };

// Edge is the top 3 px in the middle of the screen, Near what lies just below them.
inline Where where(const Screen &s, double x, double y)
{
    const double middle = s.x + s.width / 2;
    if (y < s.y || y >= s.y + AwayPx || x < middle - HalfWidth || x >= middle + HalfWidth) {
        return Where::Away;
    }
    return y < s.y + EdgePx ? Where::Edge : Where::Near;
}

// Follows one pointer. moved() says what to do with the one timer there is: it runs only while the
// pointer is held against the edge, and one visit gives one push at most.
class Hold
{
public:
    enum class Timer { Leave, Start, Stop };

    Timer moved(Where at)
    {
        const bool was = m_edge;
        m_edge = at == Where::Edge;
        if (at == Where::Away) {
            m_spent = false;
        }
        return m_edge == was || m_spent ? Timer::Leave : m_edge ? Timer::Start : Timer::Stop;
    }
    // This visit is for something else (a click or the wheel for the window below, a bar that comes).
    Timer used()
    {
        if (!m_edge || m_spent) {
            return Timer::Leave;
        }
        m_spent = true;
        return Timer::Stop;
    }
    // The time is over. True once for each visit.
    bool elapsed()
    {
        const bool push = m_edge && !m_spent;
        m_spent = m_spent || push;
        return push;
    }

private:
    bool m_edge = false;
    bool m_spent = false;
};

// ---- Crest's line on the lower edge of a bar that is shown (Rest=always) ----

// The place that counts as on the line: the bar's lowest rows, and so much more than the line at each side.
// Nothing here takes a click, so a button of the bar that reaches into these rows keeps its own.
inline constexpr double LineHigh = 8;
inline constexpr double LineAside = 8;
// How long the pointer must rest there, as on Crest's tab (hoverOpenMs in the look).
inline constexpr int RestMs = 300;
// A pointer that has gone further than this is on its way: the time starts again.
inline constexpr double StillPx = 8;

// `bottom`: how far down the bar reaches; `width`: how wide the line is.
inline bool onLine(const Screen &s, double bottom, double width, double x, double y)
{
    const double middle = s.x + s.width / 2, half = width / 2 + LineAside;
    return width > 0 && y >= s.y + bottom - LineHigh && y < s.y + bottom && x >= middle - half && x < middle + half;
}

// Follows the pointer on that place. Start and Stop are for its one timer; Over: Crest was told that the pointer
// rests there, and it has left.
class Rest
{
public:
    enum class Do { Nothing, Start, Stop, Over };

    Do moved(bool on, double x, double y)
    {
        const bool was = m_on, told = m_told;
        m_on = on;
        if (!on) {
            m_told = m_spent = m_click = false;
            return !was ? Do::Nothing : told ? Do::Over : Do::Stop;
        }
        const double dx = x - m_x, dy = y - m_y;
        if (was && (m_told || m_spent || m_click || dx * dx + dy * dy < StillPx * StillPx)) {
            return Do::Nothing;
        }
        m_x = x;
        m_y = y;
        return Do::Start;
    }
    // A click that began and ended here: when the bar has opened nothing for it, it was meant for the line.
    Do button(bool left, bool down)
    {
        if (!m_on || m_spent) {
            return Do::Nothing;
        }
        if (left && !down && m_click) {
            m_click = false;
            return Do::Start;
        }
        m_click = left && down;
        m_spent = !m_click;
        return Do::Stop;
    }
    // The wheel here is for something else.
    Do used() { return button(false, true); }
    // The time is over. `other`: a menu or panel of the bar has come, or the pointer is busy.
    Do elapsed(bool other)
    {
        if (!m_on || m_spent || m_click) {
            return Do::Nothing;
        }
        const bool told = m_told;
        m_spent = other;
        m_told = !other;
        return !other ? Do::Start : told ? Do::Over : Do::Nothing;
    }

private:
    bool m_on = false, m_told = false, m_spent = false, m_click = false;
    double m_x = 0, m_y = 0;
};

} // namespace NizhoCrestEdge
