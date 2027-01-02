// Ribbon Dock, Nizho look: measured points, layout anchors and sizes.
//
// Drawn from the approved stills ribbon-dock-v2.png and ribbon-dock-v2-states.png. Every outline
// point is a position read off the reference image behind those stills, in reference pixels
// (reference px; 1 reference px = S screen px at size factor 1.0). Values are copied unchanged from
// the stills' geometry; do not tidy or round them, the tests compare against them.
//
// Marks: the dark mark is the tracked Nizho file website/img/nizho-mark-on-dark.png (nizho commit 02f1582;
// the site later moved to nizho-os/nizhoweb, so read it with `git show 02f1582:website/img/nizho-mark-on-dark.png`).
// It is byte-identical to the still's dark mark. The light mark is assets/branding/nizho-mark.png.
.pragma library

var S = 1440 / 866;          // screen px per reference px at size factor 1.0
var RCX = 861.5;             // reference screen centre x
var RBOT = 473.5;            // reference screen bottom edge y

// The dock's size follows the screen: an app icon is this share of the screen's logical height, a whole even number of px
// between these two. The rest of the dock keeps its proportion to the icon (Ribbon.sizeFor);
// the name label and the menu do not change.
var ICON_SHARE = 0.028;
var ICON_RANGE = [32, 42];

// Outline, reference px. Left: the foot flattening into the screen's bottom edge, the sloped rise,
// the round crown, the long shoulder easing into the top edge. Right: corner, wall, foot.
var LEFT = [[548, 473.5], [566, 473.2], [578, 472.3], [588, 469.6], [595, 464.0], [600, 455.5],
            [605, 443.0], [610, 429.5], [614, 420.0], [619, 412.6], [625, 407.8], [632, 405.0],
            [640, 404.2], [648, 405.0], [656, 407.4], [664, 409.9], [672, 412.4], [680, 413.5], [692, 413.5]];
var RIGHT = [[1104, 413.5], [1116, 413.5], [1123, 415.3], [1128, 418.8], [1131, 423.6], [1132.4, 430],
             [1132.4, 452], [1133.6, 460.5], [1136.4, 466.6], [1141, 470.8], [1148, 473.0], [1160, 473.5],
             [1176, 473.5]];

// The hill lobe's right flank (the fold line), brightest pixel per row, reference px.
var FLANK = [[656, 407.4], [661, 413.0], [664, 417.0], [666.2, 420.5], [667.8, 424.5], [669.2, 428.5], [670.6, 433.0],
             [671.8, 438.0], [673.0, 442.5], [674.6, 447.0], [676.2, 451.0], [678.0, 455.0], [680.6, 458.8],
             [684.0, 461.6], [689.0, 463.4], [696, 464.0]];
var FOLD_HEAD = [651, 401.8];     // the fold leaves the outline here
var FOLD_TAIL = [704, 464.0];     // and ends here, under the pill
var PILL_SIDE_HEAD = [[664, 417.0], [666.8, 422.0]];   // the pill's left side starts on the fold curve

// Lobe closing curve: from the fold's foot down into the hill's left foot (reference px).
var LOBE = {x0: 500, yBottom: 476, yTop: 380, ctrl1: [678, 457], ctrl2: [628, 462], end: [596, 476]};

// Layout anchors, reference px.
var TOP_Y = 414;                  // straight top edge
var CROWN_Y = 404.2;              // the highest point of the outline (the crown over the mark)
var CENTER_Y = 442.5;             // centre line of the content
var PILL = [674, 422, 946, 464];  // apps pill: x0, y0, x1, y1
var PILL_CAP_X = 700;            // where the left caret end starts: just right of the pill's curved side
var APP_X = [718, 764.5, 811, 857.5, 904];
var PITCH = 46.5;                 // distance between app slots
var BASE_SLOTS = 5;               // the approved still shows five slots
var CELLS = {x: 970, w: 31, gap: 3.5, h: 30, count: 3};
var GRID_X = 1105.5;
var TRASH_C = 44.0;               // grid centre to the Trash icon's centre
var TRASH_W = 48.8;               // length the Trash adds to the dock (approved still ribbon-dock-v2-trash.png)
var MARK = {x: 640, y: 438};
var FOOT_X = 564.5;              // where the outline's curve meets the bottom row: the drawn foot (the path itself runs on to 548, off the screen)
var EDGE_X = [548, 1176];         // outline extent, left foot to right foot

// Sizes at factor 1.0, screen px.
var ICON = 40;                    // app icon box
var ICON_DRAWN = 42;              // drawn width of every icon
var MARK_SIZE = [50, 40];
var PLATE = 52;
var PILL_RADIUS = 24;
var CELL_RADIUS = 10;
var GRID_DOT = 6;
var GRID_PITCH = 10;
var DOT = 5;                      // running dot, minimum 4
var BAR = [12, 5];                // in-use bar, height minimum 4
var INDICATOR_DROP = 9;           // from the icon's bottom edge to the indicator centre
var EDGE_WIDTH = 2;               // edge lines are 2 px strokes clipped to their shape: 1 px visible

// Drawn width of each app icon as a share of its box: Files, Terminal, Firefox, Settings, Photos.
var APP_SHARE = [0.845, 0.845, 0.9475, 0.875, 0.90];
