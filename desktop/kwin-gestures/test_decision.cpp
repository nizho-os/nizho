#include "decision.h"

#include <cstdio>
#include <cstring>

using namespace NizhoGestures;

static int failures = 0;
#define CHECK(cond) do { if (!(cond)) { std::printf("FAIL line %d: %s\n", __LINE__, #cond); ++failures; } } while (0)

int main()
{
    CHECK(decide(3, Direction::Up, 1, true, false) == Action::Overview);
    CHECK(decide(3, Direction::Down, 1, true, false) == Action::ShowDesktop);
    CHECK(decide(3, Direction::Left, 1, true, false) == Action::None);
    CHECK(decide(3, Direction::Right, 1, true, false) == Action::None);
    CHECK(decide(4, Direction::Up, 1, true, false) == Action::None);
    CHECK(decide(4, Direction::Down, 1, true, false) == Action::None);
    CHECK(decide(2, Direction::Up, 1, true, false) == Action::None);
    CHECK(decide(3, Direction::Up, 2, true, false) == Action::None);
    CHECK(decide(3, Direction::Down, 3, true, false) == Action::None);
    CHECK(decide(3, Direction::Up, 1, false, false) == Action::None);
    CHECK(decide(3, Direction::Down, 1, false, false) == Action::None);
    CHECK(decide(3, Direction::None, 1, true, false) == Action::None);
    // With the overview open, down closes it; everything else stays as it is.
    CHECK(decide(3, Direction::Down, 1, true, true) == Action::CloseOverview);
    CHECK(decide(3, Direction::Up, 1, true, true) == Action::Overview);
    CHECK(decide(3, Direction::Left, 1, true, true) == Action::None);
    CHECK(decide(4, Direction::Down, 1, true, true) == Action::None);
    CHECK(decide(3, Direction::Down, 2, true, true) == Action::None);
    CHECK(decide(3, Direction::Down, 1, false, true) == Action::None);
    // Direction from the summed delta: clean up/down, sideways, diagonal, tiny, empty.
    CHECK(directionFromDelta(4, -300) == Direction::Up);
    CHECK(directionFromDelta(-10, 250) == Direction::Down);
    CHECK(directionFromDelta(300, 20) == Direction::Right);
    CHECK(directionFromDelta(-300, -20) == Direction::Left);
    CHECK(directionFromDelta(250, -260) == Direction::None);
    CHECK(directionFromDelta(0, -30) == Direction::None);
    CHECK(directionFromDelta(0, 0) == Direction::None);
    // A swipe that was cancelled is reported as no delta at all, so it acts on nothing.
    CHECK(decide(3, directionFromDelta(0, 0), 1, true, false) == Action::None);
    CHECK(decide(3, directionFromDelta(0, -300), 1, true, false) == Action::Overview);
    CHECK(decide(3, directionFromDelta(0, 300), 1, true, false) == Action::ShowDesktop);
    CHECK(decide(3, directionFromDelta(300, 0), 1, true, false) == Action::None);
    CHECK(std::strcmp(shortcutName(Action::Overview), "Overview") == 0);
    CHECK(std::strcmp(shortcutName(Action::ShowDesktop), "Nizho Show Desktop") == 0);
    CHECK(shortcutName(Action::CloseOverview)[0] == '\0');
    CHECK(shortcutName(Action::None)[0] == '\0');
    if (failures == 0) {
        std::printf("all decision tests passed\n");
    }
    return failures ? 1 : 0;
}
