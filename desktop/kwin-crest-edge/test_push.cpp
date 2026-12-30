#include "push.h"

#include <cstdio>

using namespace NizhoCrestEdge;

static int failures = 0;
#define CHECK(cond) do { if (!(cond)) { std::printf("FAIL line %d: %s\n", __LINE__, #cond); ++failures; } } while (0)

int main()
{
    const Screen one{0, 0, 1920}, right{1920, 200, 1280};
    using W = Where;
    // the place: 300 px in the middle, the top 3 px
    CHECK(where(one, 960, 0) == W::Edge);
    CHECK(where(one, 810, 0) == W::Edge);
    CHECK(where(one, 1109.5, 0.9) == W::Edge);
    CHECK(where(one, 809.9, 0) == W::Away);
    CHECK(where(one, 1110, 0) == W::Away);
    CHECK(where(one, 960, 2.9) == W::Edge);   // the top 3 px count
    CHECK(where(one, 960, 3) == W::Near);
    CHECK(where(one, 960, 7.9) == W::Near);
    CHECK(where(one, 960, 8) == W::Away);
    CHECK(where(one, 960, -0.1) == W::Away);
    // a second screen that starts lower
    CHECK(where(right, 2560, 200) == W::Edge);
    CHECK(where(right, 2560, 0) == W::Away);
    CHECK(where(right, 960, 200) == W::Away);
    CHECK(nearTop(right, 263));
    CHECK(!nearTop(right, 264));
    CHECK(!nearTop(right, 199));

    using T = Hold::Timer;
    Hold h;
    CHECK(!h.elapsed());                     // nothing held, nothing pushed
    CHECK(h.moved(W::Away) == T::Leave);
    CHECK(h.moved(W::Edge) == T::Start);
    CHECK(h.moved(W::Edge) == T::Leave);     // moving along the edge does not start the time again
    CHECK(h.elapsed());
    CHECK(!h.elapsed());                     // one push for one visit
    CHECK(h.moved(W::Near) == T::Leave);
    CHECK(h.moved(W::Edge) == T::Leave);     // a pixel down and up again is the same visit
    CHECK(!h.elapsed());
    CHECK(h.moved(W::Away) == T::Stop);
    CHECK(h.moved(W::Edge) == T::Start);     // came again
    CHECK(h.moved(W::Near) == T::Stop);      // left in time
    CHECK(!h.elapsed());
    CHECK(h.moved(W::Edge) == T::Start);     // still pushing: the time starts anew
    CHECK(h.used() == T::Stop);              // a click at the very top is for the window below
    CHECK(!h.elapsed());
    CHECK(h.moved(W::Near) == T::Leave);
    CHECK(h.moved(W::Edge) == T::Leave);     // and still is, until the pointer has gone away
    CHECK(!h.elapsed());
    CHECK(h.used() == T::Leave);
    CHECK(h.moved(W::Away) == T::Stop);
    CHECK(h.moved(W::Edge) == T::Start);
    CHECK(h.elapsed());

    // ---- the line on the lower edge of a shown bar of 36 px: 96 px wide, or 200 while something plays ----
    CHECK(onLine(one, 36, 96, 960, 28));
    CHECK(onLine(one, 36, 96, 960, 35.9));
    CHECK(!onLine(one, 36, 96, 960, 27.9));      // the bar's own rows
    CHECK(!onLine(one, 36, 96, 960, 36));        // the window below
    CHECK(onLine(one, 36, 96, 904, 32));
    CHECK(!onLine(one, 36, 96, 903.9, 32));
    CHECK(!onLine(one, 36, 96, 1016, 32));
    CHECK(onLine(one, 36, 200, 1016, 32));
    CHECK(!onLine(one, 36, 0, 960, 32));         // nobody has said how wide it is
    CHECK(onLine(right, 36, 96, 2560, 230) && !onLine(right, 36, 96, 2560, 30));

    using D = NizhoCrestEdge::Rest::Do;
    NizhoCrestEdge::Rest r;
    CHECK(r.elapsed(false) == D::Nothing);
    CHECK(r.moved(false, 960, 100) == D::Nothing);
    CHECK(r.moved(true, 960, 34) == D::Start);
    CHECK(r.moved(true, 963, 32) == D::Nothing); // a hand is never quite still
    CHECK(r.moved(true, 970, 32) == D::Start);   // on its way along the bar
    CHECK(r.moved(false, 970, 20) == D::Stop);   // only passed over
    CHECK(r.elapsed(false) == D::Nothing);
    CHECK(r.moved(true, 960, 34) == D::Start);
    CHECK(r.elapsed(false) == D::Start);         // rested: Crest is told
    CHECK(r.moved(true, 990, 34) == D::Nothing); // once for each visit
    CHECK(r.moved(false, 990, 40) == D::Over);
    CHECK(r.moved(false, 990, 50) == D::Nothing);
    // a click: the bar has 300 ms to open something of its own
    CHECK(r.moved(true, 960, 30) == D::Start);
    CHECK(r.button(true, true) == D::Stop);
    CHECK(r.moved(true, 975, 30) == D::Nothing);
    CHECK(r.elapsed(false) == D::Nothing);
    CHECK(r.button(true, false) == D::Start);
    CHECK(r.elapsed(true) == D::Nothing);        // it did
    CHECK(r.moved(true, 960, 30) == D::Nothing);
    CHECK(r.moved(false, 960, 50) == D::Stop);
    CHECK(r.moved(true, 960, 30) == D::Start);
    CHECK(r.button(true, true) == D::Stop);
    CHECK(r.button(true, false) == D::Start);
    CHECK(r.elapsed(false) == D::Start);         // it did not: the click was for the line
    CHECK(r.button(true, true) == D::Stop);      // and again, now on the pill: Crest goes
    CHECK(r.button(true, false) == D::Start);
    CHECK(r.elapsed(true) == D::Over);
    CHECK(r.moved(false, 960, 50) == D::Stop);
    // what is no rest: another button, the wheel, a drag that ends here
    CHECK(r.moved(true, 960, 30) == D::Start);
    CHECK(r.button(false, true) == D::Stop);
    CHECK(r.button(false, false) == D::Nothing);
    CHECK(r.moved(true, 975, 30) == D::Nothing);
    CHECK(r.moved(false, 960, 50) == D::Stop);
    CHECK(r.moved(true, 960, 30) == D::Start);
    CHECK(r.used() == D::Stop);
    CHECK(r.elapsed(false) == D::Nothing);
    CHECK(r.moved(false, 960, 50) == D::Stop);
    CHECK(r.moved(true, 960, 30) == D::Start);
    CHECK(r.button(true, false) == D::Stop);     // pressed elsewhere
    CHECK(r.elapsed(false) == D::Nothing);
    if (failures == 0) {
        std::printf("all push tests passed\n");
    }
    return failures ? 1 : 0;
}
