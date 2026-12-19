.pragma library
// One damped spring step. `vel` keeps every spring's velocity under `key`, so a retarget in
// mid-flight keeps its velocity (an interrupt never snaps).
function spring(vel, key, value, target, k, ratio, dt) {
    vel[key] += (k * (target - value) - 2 * ratio * Math.sqrt(k) * vel[key]) * dt
    return value + vel[key] * dt
}
