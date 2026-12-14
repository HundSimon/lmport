// SPDX-License-Identifier: GPL-3.0-or-later
//! LiveMaker component property ids (enum numbering; scripts use id - 1).
pub const PROP_NAMES: [&str; 174] = [
    "PR_NONE",
    "PR_NAME",
    "PR_PARENT",
    "PR_SOURCE",
    "PR_LEFT",
    "PR_TOP",
    "PR_WIDTH",
    "PR_HEIGHT",
    "PR_ZOOMX",
    "PR_COLOR",
    "PR_BORDERWIDTH",
    "PR_BORDERCOLOR",
    "PR_ALPHA",
    "PR_PRIORITY",
    "PR_OFFSETX",
    "PR_OFFSETY",
    "PR_FONTNAME",
    "PR_FONTHEIGHT",
    "PR_FONTSTYLE",
    "PR_LINESPACE",
    "PR_FONTCOLOR",
    "PR_FONTLINKCOLOR",
    "PR_FONTBORDERCOLOR",
    "PR_FONTHOVERCOLOR",
    "PR_FONTHOVERSTYLE",
    "PR_HOVERCOLOR",
    "PR_ANTIALIAS",
    "PR_DELAY",
    "PR_PAUSED",
    "PR_VOLUME",
    "PR_REPEAT",
    "PR_BALANCE",
    "PR_ANGLE",
    "PR_ONPLAYING",
    "PR_ONNOTIFY",
    "PR_ONMOUSEMOVE",
    "PR_ONMOUSEOUT",
    "PR_ONLBTNDOWN",
    "PR_ONLBTNUP",
    "PR_ONRBTNDOWN",
    "PR_ONRBTNUP",
    "PR_ONWHEELDOWN",
    "PR_ONWHEELUP",
    "PR_BRIGHTNESS",
    "PR_ONPLAYEND",
    "PR_INDEX",
    "PR_COUNT",
    "PR_ONLINK",
    "PR_VISIBLE",
    "PR_COLCOUNT",
    "PR_ROWCOUNT",
    "PR_TEXT",
    "PR_MARGINX",
    "PR_MARGINY",
    "PR_HALIGN",
    "PR_BORDERSOURCETL",
    "PR_BORDERSOURCETC",
    "PR_BORDERSOURCETR",
    "PR_BORDERSOURCECL",
    "PR_BORDERSOURCECC",
    "PR_BORDERSOURCECR",
    "PR_BORDERSOURCEBL",
    "PR_BORDERSOURCEBC",
    "PR_BORDERSOURCEBR",
    "PR_BORDERHALIGNT",
    "PR_BORDERHALIGNC",
    "PR_BORDERHALIGNB",
    "PR_BORDERVALIGNL",
    "PR_BORDERVALIGNC",
    "PR_BORDERVALIGNR",
    "PR_SCROLLSOURCE",
    "PR_CHECKSOURCE",
    "PR_AUTOSCRAP",
    "PR_ONSELECT",
    "PR_RCLICKSCRAP",
    "PR_ONOPENING",
    "PR_ONOPENED",
    "PR_ONCLOSING",
    "PR_ONCLOSED",
    "PR_CARETX",
    "PR_CARETY",
    "PR_IGNOREMOUSE",
    "PR_TEXTPAUSED",
    "PR_TEXTDELAY",
    "PR_HOVERSOURCE",
    "PR_PRESSEDSOURCE",
    "PR_GROUPINDEX",
    "PR_ALLOWALLUP",
    "PR_SELECTED",
    "PR_CAPTUREMASK",
    "PR_POWER",
    "PR_ORIGWIDTH",
    "PR_ORIGHEIGHT",
    "PR_APPEARX",
    "PR_APPEARY",
    "PR_PARTMOTION",
    "PR_PARAM",
    "PR_PARAM2",
    "PR_TOPINDEX",
    "PR_READONLY",
    "PR_CURSOR",
    "PR_POSZOOMED",
    "PR_ONPLAYSTART",
    "PR_PARAM3",
    "PR_ONMOUSEIN",
    "PR_ONMAPIN",
    "PR_ONMAPOUT",
    "PR_MAPSOURCE",
    "PR_AMP",
    "PR_WAVELEN",
    "PR_SCROLLX",
    "PR_SCROLLY",
    "PR_FLIPH",
    "PR_FLIPV",
    "PR_ONIDLE",
    "PR_DISTANCEX",
    "PR_DISTANCEY",
    "PR_CLIPLEFT",
    "PR_CLIPTOP",
    "PR_CLIPWIDTH",
    "PR_CLIPHEIGHT",
    "PR_DURATION",
    "PR_THUMBSOURCE",
    "PR_BUTTONSOURCE",
    "PR_MIN",
    "PR_MAX",
    "PR_VALUE",
    "PR_ORIENTATION",
    "PR_SMALLCHANGE",
    "PR_LARGECHANGE",
    "PR_MAPTEXT",
    "PR_GLYPHWIDTH",
    "PR_GLYPHHEIGHT",
    "PR_ZOOMY",
    "PR_CLICKEDSOURCE",
    "PR_ANIPAUSED",
    "PR_ONHOLD",
    "PR_ONRELEASE",
    "PR_REVERSE",
    "PR_PLAYING",
    "PR_REWINDONLOAD",
    "PR_COMPOTYPE",
    "PR_FONTSHADOWCOLOR",
    "PR_FONTBORDER",
    "PR_FONTSHADOW",
    "PR_ONKEYDOWN",
    "PR_ONKEYUP",
    "PR_ONKEYREPEAT",
    "PR_HANDLEKEY",
    "PR_ONFOCUSIN",
    "PR_ONFOCUSOUT",
    "PR_OVERLAY",
    "PR_TAG",
    "PR_CAPTURELINK",
    "PR_FONTHOVERBORDER",
    "PR_FONTHOVERBORDERCOLOR",
    "PR_FONTHOVERSHADOW",
    "PR_FONTHOVERSHADOWCOLOR",
    "PR_BARSIZE",
    "PR_MUTEONLOAD",
    "PR_PLUSX",
    "PR_PLUSY",
    "PR_CARETHEIGHT",
    "PR_REPEATPOS",
    "PR_BLURSPAN",
    "PR_BLURDELAY",
    "PR_FONTCHANGEABLED",
    "PR_IMEMODE",
    "PR_FLOATANGLE",
    "PR_FLOATZOOMX",
    "PR_FLOATZOOMY",
    "PR_CAPMASKLEVEL",
    "PR_PADDINGLEFT",
    "PR_PADDING_RIGHT",
];

pub const PR_NONE: u16 = 0;
pub const PR_NAME: u16 = 1;
pub const PR_PARENT: u16 = 2;
pub const PR_SOURCE: u16 = 3;
pub const PR_LEFT: u16 = 4;
pub const PR_TOP: u16 = 5;
pub const PR_WIDTH: u16 = 6;
pub const PR_HEIGHT: u16 = 7;
pub const PR_ZOOMX: u16 = 8;
pub const PR_COLOR: u16 = 9;
pub const PR_BORDERWIDTH: u16 = 10;
pub const PR_BORDERCOLOR: u16 = 11;
pub const PR_ALPHA: u16 = 12;
pub const PR_PRIORITY: u16 = 13;
pub const PR_OFFSETX: u16 = 14;
pub const PR_OFFSETY: u16 = 15;
pub const PR_FONTNAME: u16 = 16;
pub const PR_FONTHEIGHT: u16 = 17;
pub const PR_FONTSTYLE: u16 = 18;
pub const PR_LINESPACE: u16 = 19;
pub const PR_FONTCOLOR: u16 = 20;
pub const PR_FONTLINKCOLOR: u16 = 21;
pub const PR_FONTBORDERCOLOR: u16 = 22;
pub const PR_FONTHOVERCOLOR: u16 = 23;
pub const PR_FONTHOVERSTYLE: u16 = 24;
pub const PR_HOVERCOLOR: u16 = 25;
pub const PR_ANTIALIAS: u16 = 26;
pub const PR_DELAY: u16 = 27;
pub const PR_PAUSED: u16 = 28;
pub const PR_VOLUME: u16 = 29;
pub const PR_REPEAT: u16 = 30;
pub const PR_BALANCE: u16 = 31;
pub const PR_ANGLE: u16 = 32;
pub const PR_ONPLAYING: u16 = 33;
pub const PR_ONNOTIFY: u16 = 34;
pub const PR_ONMOUSEMOVE: u16 = 35;
pub const PR_ONMOUSEOUT: u16 = 36;
pub const PR_ONLBTNDOWN: u16 = 37;
pub const PR_ONLBTNUP: u16 = 38;
pub const PR_ONRBTNDOWN: u16 = 39;
pub const PR_ONRBTNUP: u16 = 40;
pub const PR_ONWHEELDOWN: u16 = 41;
pub const PR_ONWHEELUP: u16 = 42;
pub const PR_BRIGHTNESS: u16 = 43;
pub const PR_ONPLAYEND: u16 = 44;
pub const PR_INDEX: u16 = 45;
pub const PR_COUNT: u16 = 46;
pub const PR_ONLINK: u16 = 47;
pub const PR_VISIBLE: u16 = 48;
pub const PR_COLCOUNT: u16 = 49;
pub const PR_ROWCOUNT: u16 = 50;
pub const PR_TEXT: u16 = 51;
pub const PR_MARGINX: u16 = 52;
pub const PR_MARGINY: u16 = 53;
pub const PR_HALIGN: u16 = 54;
pub const PR_BORDERSOURCETL: u16 = 55;
pub const PR_BORDERSOURCETC: u16 = 56;
pub const PR_BORDERSOURCETR: u16 = 57;
pub const PR_BORDERSOURCECL: u16 = 58;
pub const PR_BORDERSOURCECC: u16 = 59;
pub const PR_BORDERSOURCECR: u16 = 60;
pub const PR_BORDERSOURCEBL: u16 = 61;
pub const PR_BORDERSOURCEBC: u16 = 62;
pub const PR_BORDERSOURCEBR: u16 = 63;
pub const PR_BORDERHALIGNT: u16 = 64;
pub const PR_BORDERHALIGNC: u16 = 65;
pub const PR_BORDERHALIGNB: u16 = 66;
pub const PR_BORDERVALIGNL: u16 = 67;
pub const PR_BORDERVALIGNC: u16 = 68;
pub const PR_BORDERVALIGNR: u16 = 69;
pub const PR_SCROLLSOURCE: u16 = 70;
pub const PR_CHECKSOURCE: u16 = 71;
pub const PR_AUTOSCRAP: u16 = 72;
pub const PR_ONSELECT: u16 = 73;
pub const PR_RCLICKSCRAP: u16 = 74;
pub const PR_ONOPENING: u16 = 75;
pub const PR_ONOPENED: u16 = 76;
pub const PR_ONCLOSING: u16 = 77;
pub const PR_ONCLOSED: u16 = 78;
pub const PR_CARETX: u16 = 79;
pub const PR_CARETY: u16 = 80;
pub const PR_IGNOREMOUSE: u16 = 81;
pub const PR_TEXTPAUSED: u16 = 82;
pub const PR_TEXTDELAY: u16 = 83;
pub const PR_HOVERSOURCE: u16 = 84;
pub const PR_PRESSEDSOURCE: u16 = 85;
pub const PR_GROUPINDEX: u16 = 86;
pub const PR_ALLOWALLUP: u16 = 87;
pub const PR_SELECTED: u16 = 88;
pub const PR_CAPTUREMASK: u16 = 89;
pub const PR_POWER: u16 = 90;
pub const PR_ORIGWIDTH: u16 = 91;
pub const PR_ORIGHEIGHT: u16 = 92;
pub const PR_APPEARX: u16 = 93;
pub const PR_APPEARY: u16 = 94;
pub const PR_PARTMOTION: u16 = 95;
pub const PR_PARAM: u16 = 96;
pub const PR_PARAM2: u16 = 97;
pub const PR_TOPINDEX: u16 = 98;
pub const PR_READONLY: u16 = 99;
pub const PR_CURSOR: u16 = 100;
pub const PR_POSZOOMED: u16 = 101;
pub const PR_ONPLAYSTART: u16 = 102;
pub const PR_PARAM3: u16 = 103;
pub const PR_ONMOUSEIN: u16 = 104;
pub const PR_ONMAPIN: u16 = 105;
pub const PR_ONMAPOUT: u16 = 106;
pub const PR_MAPSOURCE: u16 = 107;
pub const PR_AMP: u16 = 108;
pub const PR_WAVELEN: u16 = 109;
pub const PR_SCROLLX: u16 = 110;
pub const PR_SCROLLY: u16 = 111;
pub const PR_FLIPH: u16 = 112;
pub const PR_FLIPV: u16 = 113;
pub const PR_ONIDLE: u16 = 114;
pub const PR_DISTANCEX: u16 = 115;
pub const PR_DISTANCEY: u16 = 116;
pub const PR_CLIPLEFT: u16 = 117;
pub const PR_CLIPTOP: u16 = 118;
pub const PR_CLIPWIDTH: u16 = 119;
pub const PR_CLIPHEIGHT: u16 = 120;
pub const PR_DURATION: u16 = 121;
pub const PR_THUMBSOURCE: u16 = 122;
pub const PR_BUTTONSOURCE: u16 = 123;
pub const PR_MIN: u16 = 124;
pub const PR_MAX: u16 = 125;
pub const PR_VALUE: u16 = 126;
pub const PR_ORIENTATION: u16 = 127;
pub const PR_SMALLCHANGE: u16 = 128;
pub const PR_LARGECHANGE: u16 = 129;
pub const PR_MAPTEXT: u16 = 130;
pub const PR_GLYPHWIDTH: u16 = 131;
pub const PR_GLYPHHEIGHT: u16 = 132;
pub const PR_ZOOMY: u16 = 133;
pub const PR_CLICKEDSOURCE: u16 = 134;
pub const PR_ANIPAUSED: u16 = 135;
pub const PR_ONHOLD: u16 = 136;
pub const PR_ONRELEASE: u16 = 137;
pub const PR_REVERSE: u16 = 138;
pub const PR_PLAYING: u16 = 139;
pub const PR_REWINDONLOAD: u16 = 140;
pub const PR_COMPOTYPE: u16 = 141;
pub const PR_FONTSHADOWCOLOR: u16 = 142;
pub const PR_FONTBORDER: u16 = 143;
pub const PR_FONTSHADOW: u16 = 144;
pub const PR_ONKEYDOWN: u16 = 145;
pub const PR_ONKEYUP: u16 = 146;
pub const PR_ONKEYREPEAT: u16 = 147;
pub const PR_HANDLEKEY: u16 = 148;
pub const PR_ONFOCUSIN: u16 = 149;
pub const PR_ONFOCUSOUT: u16 = 150;
pub const PR_OVERLAY: u16 = 151;
pub const PR_TAG: u16 = 152;
pub const PR_CAPTURELINK: u16 = 153;
pub const PR_FONTHOVERBORDER: u16 = 154;
pub const PR_FONTHOVERBORDERCOLOR: u16 = 155;
pub const PR_FONTHOVERSHADOW: u16 = 156;
pub const PR_FONTHOVERSHADOWCOLOR: u16 = 157;
pub const PR_BARSIZE: u16 = 158;
pub const PR_MUTEONLOAD: u16 = 159;
pub const PR_PLUSX: u16 = 160;
pub const PR_PLUSY: u16 = 161;
pub const PR_CARETHEIGHT: u16 = 162;
pub const PR_REPEATPOS: u16 = 163;
pub const PR_BLURSPAN: u16 = 164;
pub const PR_BLURDELAY: u16 = 165;
pub const PR_FONTCHANGEABLED: u16 = 166;
pub const PR_IMEMODE: u16 = 167;
pub const PR_FLOATANGLE: u16 = 168;
pub const PR_FLOATZOOMX: u16 = 169;
pub const PR_FLOATZOOMY: u16 = 170;
pub const PR_CAPMASKLEVEL: u16 = 171;
pub const PR_PADDINGLEFT: u16 = 172;
pub const PR_PADDING_RIGHT: u16 = 173;

pub fn prop_id(name: &str) -> Option<u16> {
    PROP_NAMES.iter().position(|n| *n == name).map(|i| i as u16)
}
