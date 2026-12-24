//! A drawing of someone of the character's class, in black, white and the color
//! of the theme. Drawn for this app.

const HAT: &str = r##"<path fill="#0a0a0a" d="M8 250 44 182 92 158H150L200 184 234 250Z"/>
    <path fill="var(--accent)" d="M92 158 120 210 150 158 162 164 126 250H112L82 163Z"/>
    <path fill="#0a0a0a" d="M84 92H156L152 142 120 174 88 142Z"/>
    <path fill="#fff" d="M120 174 152 142 154 118 140 146 120 158 107 150Z"/>
    <path fill="#fff" d="M86 104 74 146 88 136 80 170 102 138 98 104Z"/>
    <path fill="#0a0a0a" d="M58 190 72 122 100 172 92 192ZM184 190 170 122 142 172 150 192Z"/>
    <path fill="#fff" d="M72 122 100 172 94 178ZM170 122 142 172 146 178Z"/>
    <path fill="var(--accent)" d="M97 117 117 126 111 132 101 127ZM143 117 123 126 129 132 139 127Z"/>
    <path fill="#0a0a0a" d="M14 112Q60 78 80 76L102 28 158 2 144 34 170 74Q206 80 232 98 170 96 122 106 66 108 14 112Z"/>
    <path fill="var(--accent)" d="M82 70 168 64 174 80Q120 76 76 88Z"/>
    <path fill="#fff" d="M102 28 158 2 114 44 104 64 92 66Z"/>"##;

const HELM: &str = r##"<path fill="#0a0a0a" d="M0 250 14 190 34 196 40 172 62 182 76 158H164L178 182 200 172 206 196 226 190 240 250Z"/>
    <path fill="#fff" d="M34 196 40 172 62 182 76 158 92 176 70 196 62 220 50 202ZM206 196 200 172 178 182 164 158 148 176 170 196 178 220 190 202Z"/>
    <path fill="#fff" d="M70 84Q24 76 20 16 44 50 82 50ZM170 84Q216 76 220 16 196 50 158 50Z"/>
    <path fill="#0a0a0a" d="M84 92H156L152 142 120 174 88 142Z"/>
    <path fill="#fff" d="M120 174 152 142 154 118 140 146 120 158 107 150Z"/>
    <path fill="var(--accent)" d="M97 117 117 126 111 132 101 127ZM143 117 123 126 129 132 139 127Z"/>
    <path fill="#fff" d="M88 138 106 146 120 140 134 146 152 138 148 180 134 194 120 226 106 194 92 180Z"/>
    <path fill="var(--accent)" d="M114 190H126L120 214Z"/>
    <path fill="#0a0a0a" d="M76 110 80 56 120 26 160 56 164 110 130 104 126 138H114L110 104Z"/>
    <path fill="var(--accent)" d="M112 32 120 26 128 32 126 100H114Z"/>
    <path fill="#fff" d="M80 56 106 36 90 62 86 98 78 102Z"/>"##;

const HOOD: &str = r##"<path fill="#fff" d="M92 52 74 34 52 36 40 12 56 24 68 20 62 0 78 18 88 32 104 46ZM148 52 166 34 188 36 200 12 184 24 172 20 178 0 162 18 152 32 136 46Z"/>
    <path fill="#0a0a0a" d="M16 250 48 180 74 158 66 104 88 54 120 34 152 54 174 104 166 158 192 180 224 250Z"/>
    <path fill="#0a0a0a" d="M84 92H156L152 142 120 174 88 142Z"/>
    <path fill="#fff" d="M120 174 152 142 154 118 140 146 120 158 107 150Z"/>
    <path fill="var(--accent)" d="M97 117 117 126 111 132 101 127ZM143 117 123 126 129 132 139 127Z"/>
    <path fill="var(--accent)" d="M88 54 120 34 152 54 174 104 166 158 152 142 158 104 120 68 82 104 88 142 74 158 66 104Z"/>
    <path fill="#fff" d="M88 54 120 34 98 66 78 102 82 140 74 158 66 104Z"/>
    <path fill="#fff" d="M104 182 120 172 136 182 120 206Z"/>
    <path fill="var(--accent)" d="M112 184 120 178 128 184 120 196Z"/>"##;

/// The inside of an SVG of 256 by 260, starting at -8, -10.
pub fn figure(class: &str) -> &'static str {
    match class {
        "barbarian" | "fighter" | "paladin" => HELM,
        "cleric" | "druid" | "monk" | "ranger" | "rogue" => HOOD,
        _ => HAT,
    }
}
