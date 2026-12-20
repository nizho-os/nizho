# Measuring motion

Run these on real hardware. A virtual machine has no GPU and no real screen: its numbers say nothing about smoothness,
and nothing from one may be quoted. Write down, with every number: machine, panel size, refresh rate, display scale,
power profile (plugged in or on battery). A result on the G14 is a result for the G14.

## 1. KWin's frame log (late frames per second)

```
scripts/measure-motion.sh kwin-on      # then log out and in again
# do the gesture 20 times: open and close the format wheel, the Overview swipe, a desktop switch ...
scripts/measure-motion.sh kwin         # prints late frames per second and the hitch ratio
scripts/measure-motion.sh kwin-off     # it writes a line per frame: turn it off afterwards
```

The log is `kwin perf statistics <output>.csv` in KWin's working directory (usually the home folder). A frame is
late when it reached the screen more than half a refresh interval after it was due. The hitch ratio is the lateness
in milliseconds per second of animation. Apple's bands: under 5 good, 5 to 10 noticeable, 10 or more distracting.
Only frames while something changed on screen are logged, so keep the run to the animation itself.

## 2. One app's own frames

```
scripts/measure-motion.sh app nizho-wheel
```

This starts the app with Qt's scene-graph timing log and reports render time per frame and the render loop in use.
Compare with the refresh interval (8.3 ms at 120 Hz, 16.7 ms at 60 Hz). The software renderer (the format wheel,
the edit window) uses its own timer loop: for those, the KWin log in step 1 is the fair measure.

## 3. Input to screen, filmed (240 fps phone video)

For touchpad gestures the KWin log cannot see the time between the finger and the picture. Film the touchpad and the
screen together with a phone at 240 fps, then step through the video frame by frame:

1. Count the frames from the first finger movement to the first movement on screen (input latency).
2. Count the frames from the finger lifting to the animation coming to rest (settle time).
3. Ten runs per gesture; report the median and the worst, with the phone's frame rate.

This is the same method Agawi used for phones in 2013. Do not compare the result with a phone or a Mac filmed by someone
else: only a side-by-side filming of both under the same light and camera counts as a comparison.

## 4. Animation speed, blind

`scripts/motion-speed-trial.sh pick` sets 1.0 or 0.75 at random for the day and does not say which. One day each,
notes each evening, then `reveal`. It changes the user's own setting only; Nizho's default stays 1.0 until the trial
says otherwise.

## What may be said

- "Smooth" or "fluid" in public text: only with the hitch ratio under 5 ms per second on named hardware for the
  interactions shown, and the machine named.
- "120 Hz animations": only for a surface measured at 120 Hz on a 120 Hz panel.
- Never "as smooth as an iPhone or a Mac".
- "Follows your fingers": only for gestures that really track the fingers (KWin's 4-finger Overview and its 3- and
  4-finger desktop swipe), not Nizho's own 3-finger swipe up.

## Considered and rejected

- **One combined animation for Show Desktop (Meta+D).** KWin's own combined animation is the `fadedesktop` effect, which
  runs when KWin's Show Desktop is used, and that path also hides the dock (the dock is a layer-shell surface and KWin hides
  it with the windows). Nizho keeps its own per-window minimise (`desktop/kwin-scripts/nizho-showdesktop`) so the dock
  stays. KWin's `minimizeall` script minimises window by window in the same way. Decided 20 Dec 2026: no change.
