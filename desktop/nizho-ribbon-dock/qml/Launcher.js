.pragma library
// Is the launcher open? The dock flips `open` when its mark or grid is clicked; the launcher itself reports each time a
// popup opens or closes (org.nizho.RibbonDock.LauncherShown), so Esc or a click elsewhere takes the mark's plate away too.
// Every top bar has its own launcher, so the reports carry the launcher's id and `ids` lists the open ones.

function report(ids, id, shown) {
    var rest = ids.filter(function (i) { return i !== id });
    return shown ? rest.concat([id]) : rest;
}

// After a click on the mark or the grid: a launcher that is open, wherever it was opened from, closes.
function clicked(open, ids) { return !(open || ids.length > 0); }

// After a report: nothing open means no plate. A launcher opened from the top bar does not light the dock.
function reported(open, ids) { return open && ids.length > 0; }
