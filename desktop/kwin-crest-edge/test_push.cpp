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
    if (failures == 0) {
        std::printf("all push tests passed\n");
    }
    return failures ? 1 : 0;
}
