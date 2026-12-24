// Plays back the way of the dice that the app worked out, with WebGL.
//
// Messages from the app: { throw }, { look }, { skip: serial }, { clear: true }.
// Messages to the app: { need: name of a look }, { done: serial }.
//
// The dice are solid ones that roll over a table, or paper ones on a stage. The
// style sheet of the theme says what those of paper look like, in `--die...`.

const NUMBERS = 8; // per die and step
const LONGEST_FRAME = 0.05; // Seconds that one frame can leave out.

const DIE_VERTEX = `
  attribute vec3 position;
  attribute vec3 normal;
  attribute vec2 uv;
  uniform vec2 size;
  uniform vec4 spot; // center, radius, height above the table
  uniform vec4 rotation;
  varying vec3 facing;
  varying vec2 at;
  varying float seam;
  vec3 turn(vec3 v) {
    return v + 2.0 * cross(rotation.xyz, cross(rotation.xyz, v) + rotation.w * v);
  }
  void main() {
    // The eye looks down along y, and z points to the bottom of the screen.
    vec3 p = turn(position);
    vec2 pixel = spot.xy + p.xz * spot.z;
    gl_Position = vec4(
      pixel.x / size.x * 2.0 - 1.0,
      1.0 - pixel.y / size.y * 2.0,
      -(spot.w + p.y) / 100.0,
      1.0
    );
    facing = turn(normal);
    at = uv;
    // What lies between two faces has no place on the texture.
    seam = uv.x < 0.003 ? 1.0 : 0.0;
  }`;

const DIE_PIXEL = `
  precision mediump float;
  uniform vec3 color;
  uniform float ink;
  uniform sampler2D numbers;
  varying vec3 facing;
  varying vec2 at;
  void main() {
    vec3 n = normalize(facing);
    vec3 body = mix(color, vec3(ink), texture2D(numbers, at).r);
    float lamp = max(dot(n, normalize(vec3(-0.45, 0.80, -0.40))), 0.0);
    float back = max(dot(n, normalize(vec3(0.70, 0.30, 0.65))), 0.0);
    vec3 light = vec3(0.34, 0.36, 0.42)
      + lamp * vec3(0.80, 0.76, 0.68)
      + back * vec3(0.10, 0.13, 0.20);
    float shine = pow(max(dot(n, normalize(vec3(-0.23, 0.95, -0.20))), 0.0), 40.0);
    gl_FragColor = vec4(body * light + shine * 0.16, 1.0);
  }`;

// Flat colors with lines between them. The side that faces the eye stands out.
const PAPER_PIXEL = `
  precision mediump float;
  uniform vec3 top;
  uniform vec3 topInk;
  uniform vec3 bright;
  uniform vec3 deep;
  uniform vec3 dark;
  uniform vec3 ink;
  uniform vec3 line;
  uniform float light;
  uniform float outline; // 1.0 to draw only what is around the die
  uniform vec2 tiles; // columns and rows of the texture
  uniform vec2 zoom;  // of the numbers on the sides, and on top
  uniform sampler2D numbers;
  varying vec3 facing;
  varying vec2 at;
  varying float seam;
  void main() {
    if (outline > 0.5) {
      gl_FragColor = vec4(line * light, 1.0);
      return;
    }
    vec3 n = normalize(facing);
    bool first = n.y > 0.93;
    if (seam > 0.5) {
      gl_FragColor = vec4((first ? topInk : line) * light, 1.0);
      return;
    }
    float lit = dot(n, normalize(vec3(-0.50, 0.75, -0.70)));
    vec3 side = first ? top : lit > 0.72 ? bright : lit > 0.3 ? deep : dark;
    vec2 tile = at * tiles;
    vec2 inside = (fract(tile) - 0.5) * (first ? zoom.y : zoom.x);
    vec2 place = (floor(tile) + 0.5 + clamp(inside, -0.48, 0.48)) / tiles;
    float number = texture2D(numbers, place).r;
    gl_FragColor = vec4(mix(side, first ? topInk : ink, number) * light, 1.0);
  }`;

const SHADOW_VERTEX = `
  attribute vec2 corner;
  uniform vec2 size;
  uniform vec4 spot;
  varying vec2 at;
  void main() {
    vec2 pixel = spot.xy + corner * spot.z;
    gl_Position = vec4(pixel.x / size.x * 2.0 - 1.0, 1.0 - pixel.y / size.y * 2.0, 0.0, 1.0);
    at = corner;
  }`;

const SHADOW_PIXEL = `
  precision mediump float;
  uniform float strength;
  varying vec2 at;
  void main() {
    float d = 1.0 - min(length(at), 1.0);
    gl_FragColor = vec4(0.0, 0.0, 0.0, strength * smoothstep(0.0, 0.6, d));
  }`;

// What a theme can set for dice of paper.
const PAPER = {
  top: ["--die-top", "#fff"],
  topInk: ["--die-top-ink", "#000"],
  bright: ["--die", "#d02030"],
  deep: ["--die-deep", "#801020"],
  dark: ["--die-dark", "#141414"],
  ink: ["--die-ink", "#fff"],
  line: ["--die-line", "#fff"],
};
// The colors go after a natural 1.
const GREY = { bright: [0.47, 0.47, 0.47], deep: [0.2, 0.2, 0.2] };
const OUTLINE = 1.025; // Size of the line around a die of paper.
const TILE = [409, 256]; // Pixels for a number on a die of paper.

function bytes(text) {
  return Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
}

class Table {
  constructor(canvas) {
    this.canvas = canvas;
    this.pen = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
    this.reset();
    canvas.addEventListener("webglcontextlost", (event) => event.preventDefault());
    canvas.addEventListener("webglcontextrestored", () => this.reset());
  }

  reset() {
    const gl = this.canvas.getContext("webgl", { antialias: true });
    if (!gl) throw new Error("no WebGL");
    this.gl = gl;
    this.looks = new Map();
    this.die = this.program(DIE_VERTEX, DIE_PIXEL);
    this.paper = this.program(DIE_VERTEX, PAPER_PIXEL);
    this.shadow = this.program(SHADOW_VERTEX, SHADOW_PIXEL);
    this.square = this.buffer(new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]));
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
  }

  program(vertex, pixel) {
    const gl = this.gl;
    const program = gl.createProgram();
    for (const [kind, source] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, pixel]]) {
      const shader = gl.createShader(kind);
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      gl.attachShader(program, shader);
    }
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      throw new Error(`shader: ${gl.getProgramInfoLog(program)}`);
    }
    return {
      program,
      attribute: (name) => gl.getAttribLocation(program, name),
      uniform: (name) => gl.getUniformLocation(program, name),
    };
  }

  buffer(data) {
    const gl = this.gl;
    const buffer = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.bufferData(gl.ARRAY_BUFFER, data, gl.STATIC_DRAW);
    return buffer;
  }

  add({ name, vertices, width, height, numbers, labels, tiles, zoom }) {
    const gl = this.gl;
    const data = new Float32Array(bytes(vertices).buffer);
    const texture = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    if (labels) {
      const page = this.written(labels, tiles);
      // As plain bytes: the canvas itself stayed black in the WebView of the emulator.
      gl.texImage2D(
        gl.TEXTURE_2D, 0, gl.RGBA, page.width, page.height, 0, gl.RGBA, gl.UNSIGNED_BYTE,
        new Uint8Array(page.data.buffer),
      );
      gl.generateMipmap(gl.TEXTURE_2D);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    } else {
      gl.texImage2D(
        gl.TEXTURE_2D, 0, gl.LUMINANCE, width, height, 0, gl.LUMINANCE, gl.UNSIGNED_BYTE,
        bytes(numbers),
      );
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    }
    for (const wrap of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) {
      gl.texParameteri(gl.TEXTURE_2D, wrap, gl.CLAMP_TO_EDGE);
    }
    const count = data.length / 8;
    this.looks.set(name, { buffer: this.buffer(data), count, texture, tiles, zoom });
  }

  /// The numbers of a die of paper, in the font of the theme.
  written(labels, [columns, rows]) {
    const page = document.createElement("canvas");
    // Powers of two, which WebGL needs to draw it smaller without flicker.
    const pixels = (tiles, size) => 2 ** Math.ceil(Math.log2(tiles * size));
    page.width = pixels(columns, TILE[0]);
    page.height = pixels(rows, TILE[1]);
    const pen = page.getContext("2d", { willReadFrequently: true });
    pen.fillStyle = "#000";
    pen.fillRect(0, 0, page.width, page.height);
    pen.fillStyle = "#fff";
    pen.textAlign = "center";
    const [width, height] = [page.width / columns, page.height / rows];
    for (const { tile, text, center: [x, y], angle, size } of labels) {
      // Every tile is 100 wide and high.
      pen.setTransform(width / 100, 0, 0, height / 100, (tile % columns) * width,
        Math.floor(tile / columns) * height);
      pen.translate(x * 100, y * 100);
      pen.rotate(angle);
      pen.font = `${size * 100}px ${this.font}`;
      const { actualBoundingBoxAscent: above, actualBoundingBoxDescent: below } =
        pen.measureText(text);
      pen.fillText(text, 0, (above - below) / 2);
    }
    return pen.getImageData(0, 0, page.width, page.height);
  }

  style(name, other) {
    return getComputedStyle(this.canvas).getPropertyValue(name).trim() || other;
  }

  /// What the theme wants the dice of paper to look like now.
  async dress() {
    this.colors = {};
    for (const [part, names] of Object.entries(PAPER)) {
      this.pen.fillStyle = this.style(...names);
      this.pen.fillRect(0, 0, 1, 1);
      const color = this.pen.getImageData(0, 0, 1, 1).data;
      this.colors[part] = Array.from(color.slice(0, 3), (v) => v / 255);
    }
    const font = this.style("--die-font", "sans-serif");
    if (font === this.font) return;
    this.font = font;
    for (const [name, { zoom }] of this.looks) {
      if (zoom) this.looks.delete(name);
    }
    const loaded = document.fonts.load(`64px ${font}`, "0123456789").catch(() => {});
    await Promise.race([loaded, new Promise((done) => setTimeout(done, 300))]);
  }

  attributes(program, buffer, parts) {
    const gl = this.gl;
    const stride = parts.reduce((sum, [, count]) => sum + count, 0) * 4;
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    let offset = 0;
    for (const [name, count] of parts) {
      const place = program.attribute(name);
      gl.enableVertexAttribArray(place);
      gl.vertexAttribPointer(place, count, gl.FLOAT, false, stride, offset);
      offset += count * 4;
    }
  }

  clear() {
    const { gl, canvas } = this;
    const scale = Math.min(window.devicePixelRatio || 1, 3);
    const width = Math.round(canvas.clientWidth * scale);
    const height = Math.round(canvas.clientHeight * scale);
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    gl.viewport(0, 0, width, height);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
  }

  /// The dice of paper. `grey` takes their colors away.
  drawPaper(size, dice, spots, atRest, grey) {
    const gl = this.gl;
    this.clear();
    gl.enable(gl.DEPTH_TEST);
    gl.useProgram(this.paper.program);
    gl.uniform2f(this.paper.uniform("size"), ...size);
    const colors = grey && atRest ? { ...this.colors, ...GREY } : this.colors;
    for (const [part, color] of Object.entries(colors)) {
      gl.uniform3f(this.paper.uniform(part), ...color);
    }
    spots.forEach(([x, y, radius, height, ...rotation], i) => {
      const { buffer, count, texture, tiles, zoom } = this.looks.get(dice[i].look);
      this.attributes(this.paper, buffer, [["position", 3], ["normal", 3], ["uv", 2]]);
      gl.bindTexture(gl.TEXTURE_2D, texture);
      gl.uniform4f(this.paper.uniform("rotation"), ...rotation);
      gl.uniform2f(this.paper.uniform("tiles"), ...tiles);
      gl.uniform2f(this.paper.uniform("zoom"), ...zoom);
      gl.uniform1f(this.paper.uniform("light"), atRest && !dice[i].kept ? 0.4 : 1);
      // A slightly larger one behind it leaves a line around the die.
      for (const [outline, larger] of [[1, OUTLINE], [0, 1]]) {
        gl.depthMask(!outline);
        gl.uniform1f(this.paper.uniform("outline"), outline);
        gl.uniform4f(this.paper.uniform("spot"), x, y, radius * larger, height);
        gl.drawArrays(gl.TRIANGLES, 0, count);
      }
    });
  }

  /// `spots` has the numbers of every die.
  draw(size, dice, spots, atRest) {
    const gl = this.gl;
    this.clear();

    gl.disable(gl.DEPTH_TEST);
    gl.useProgram(this.shadow.program);
    gl.uniform2f(this.shadow.uniform("size"), ...size);
    this.attributes(this.shadow, this.square, [["corner", 2]]);
    for (const [x, y, radius, height] of spots) {
      if (radius === 0) continue;
      const above = Math.max(height - 1, 0);
      const away = radius * (0.12 + above * 0.25);
      gl.uniform4f(
        this.shadow.uniform("spot"), x + away, y + away, radius * (1.35 + above * 0.12), 0,
      );
      gl.uniform1f(this.shadow.uniform("strength"), 0.6 / (1 + above * 0.4));
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    }

    gl.enable(gl.DEPTH_TEST);
    gl.useProgram(this.die.program);
    gl.uniform2f(this.die.uniform("size"), ...size);
    spots.forEach(([x, y, radius, height, ...rotation], i) => {
      if (radius === 0) return;
      const { look, color, ink, rest } = dice[i];
      const { buffer, count, texture } = this.looks.get(look);
      this.attributes(this.die, buffer, [["position", 3], ["normal", 3], ["uv", 2]]);
      gl.bindTexture(gl.TEXTURE_2D, texture);
      gl.uniform4f(this.die.uniform("spot"), x, y, radius, height);
      gl.uniform4f(this.die.uniform("rotation"), ...rotation);
      gl.uniform3f(this.die.uniform("color"), ...(atRest ? rest : color));
      gl.uniform1f(this.die.uniform("ink"), ink);
      gl.drawArrays(gl.TRIANGLES, 0, count);
    });
  }
}

/// The dice between two steps.
function between(frames, dice, step) {
  const steps = frames.length / (dice * NUMBERS);
  const from = Math.min(Math.floor(step), steps - 1);
  const to = Math.min(from + 1, steps - 1);
  const part = Math.min(step - from, 1);
  const spots = [];
  for (let die = 0; die < dice; die++) {
    const at = (s) => (s * dice + die) * NUMBERS;
    const a = frames.subarray(at(from), at(from) + NUMBERS);
    const b = frames.subarray(at(to), at(to) + NUMBERS);
    // A quaternion and its negative are the same rotation.
    const same = a[4] * b[4] + a[5] * b[5] + a[6] * b[6] + a[7] * b[7] < 0 ? -1 : 1;
    const spot = Array.from(a, (v, i) => v + ((i < 4 ? b[i] : b[i] * same) - v) * part);
    const length = Math.hypot(...spot.slice(4)) || 1;
    for (let i = 4; i < NUMBERS; i++) spot[i] /= length;
    spots.push(spot);
  }
  return spots;
}

let table = null;
let rolling = null;

function missing() {
  return rolling.dice.map((die) => die.look).find((name) => !table.looks.has(name));
}

function play(now) {
  if (!rolling || rolling.done) return;
  const { serial, size, dice, frames, step, paper, natural } = rolling;
  const last = frames.length / (dice.length * NUMBERS) - 1;
  try {
    if (missing()) {
      ask();
      return;
    }
    if (rolling.before !== null) {
      rolling.time += Math.min((now - rolling.before) / 1000, LONGEST_FRAME);
    }
    rolling.before = now;
    if (rolling.skip) rolling.time = Infinity;
    const at = Math.min(rolling.time / step, last);
    rolling.done = at >= last;
    const spots = between(frames, dice.length, at);
    if (paper) {
      table.drawPaper(size, dice, spots, rolling.done, natural === 1);
    } else {
      table.draw(size, dice, spots, rolling.done);
    }
  } catch (problem) {
    // The result counts, also without a picture.
    console.error("dice", problem);
    rolling.done = true;
  }
  if (rolling.done) {
    dioxus.send({ done: serial });
  } else {
    requestAnimationFrame(play);
  }
}

function ask() {
  const need = missing();
  if (need) {
    dioxus.send({ need });
  } else {
    requestAnimationFrame(play);
  }
}

while (true) {
  const message = await dioxus.recv();
  try {
    if (message.throw) {
      const thrown = JSON.parse(message.throw);
      rolling = {
        ...thrown,
        frames: new Float32Array(bytes(thrown.frames).buffer),
        time: 0,
        before: null,
        skip: false,
        done: false,
      };
      table ??= new Table(document.getElementById("dice-table"));
      table.clear();
      if (thrown.paper) await table.dress();
      ask();
    } else if (message.look) {
      table.add(JSON.parse(message.look));
      if (rolling) ask();
    } else if (message.skip && rolling?.serial === message.skip) {
      rolling.skip = true;
    } else if (message.clear) {
      rolling = null;
      table?.clear();
    }
  } catch (problem) {
    console.error("dice", problem);
    if (rolling && !rolling.done) {
      rolling.done = true;
      dioxus.send({ done: rolling.serial });
    }
  }
}
