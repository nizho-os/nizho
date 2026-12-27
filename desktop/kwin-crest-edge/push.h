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

} // namespace NizhoCrestEdge
