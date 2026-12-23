// Plays back the way of the dice that the app worked out, with WebGL.
//
// Messages from the app: { throw }, { look }, { skip: serial }, { clear: true }.
// Messages to the app: { need: name of a look }, { done: serial }.

const NUMBERS = 8; // per die and step
const EDGE = 16; // Width in pixels of the soft edge around the numbers.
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
  uniform vec3 ink;
  uniform vec3 line;
  uniform float light;
  uniform float paper; // 1.0 for flat sides with lines between them
  uniform float bold;  // pixels
  uniform sampler2D numbers;
  varying vec3 facing;
  varying vec2 at;
  varying float seam;
  void main() {
    vec3 n = normalize(facing);
    float inside = (texture2D(numbers, at).r - 0.5) * ${EDGE}.0;
    float number = clamp(inside + bold + 0.5, 0.0, 1.0);
    if (paper > 0.5) {
      float lit = max(dot(n, normalize(vec3(-0.45, 0.80, -0.40))), 0.0);
      vec3 side = mix(color * mix(0.42, 1.0, lit * lit), ink, number);
      gl_FragColor = vec4(mix(side, line, step(0.5, seam)) * light, 1.0);
      return;
    }
    vec3 body = mix(color, ink, number);
    float lamp = max(dot(n, normalize(vec3(-0.45, 0.80, -0.40))), 0.0);
    float back = max(dot(n, normalize(vec3(0.70, 0.30, 0.65))), 0.0);
    vec3 light = vec3(0.34, 0.36, 0.42)
      + lamp * vec3(0.80, 0.76, 0.68)
      + back * vec3(0.10, 0.13, 0.20);
    float shine = pow(max(dot(n, normalize(vec3(-0.23, 0.95, -0.20))), 0.0), 40.0);
    gl_FragColor = vec4(body * light + shine * 0.16, 1.0);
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

  add({ name, vertices, width, height, numbers }) {
    const gl = this.gl;
    const data = new Float32Array(bytes(vertices).buffer);
    const texture = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.texImage2D(
      gl.TEXTURE_2D, 0, gl.LUMINANCE, width, height, 0, gl.LUMINANCE, gl.UNSIGNED_BYTE,
      bytes(numbers),
    );
    for (const filter of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) {
      gl.texParameteri(gl.TEXTURE_2D, filter, gl.LINEAR);
    }
    for (const wrap of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) {
      gl.texParameteri(gl.TEXTURE_2D, wrap, gl.CLAMP_TO_EDGE);
    }
    this.looks.set(name, { buffer: this.buffer(data), count: data.length / 8, texture });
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

  /// A color of the theme, or null if it does not set this one.
  color(name) {
    const text = getComputedStyle(this.canvas).getPropertyValue(name).trim();
    if (!text) return null;
    this.pen.fillStyle = text;
    this.pen.fillRect(0, 0, 1, 1);
    return Array.from(this.pen.getImageData(0, 0, 1, 1).data.slice(0, 3), (v) => v / 255);
  }

  /// Gives the dice the colors of the theme. A theme that sets `--die` gets dice
  /// of paper; the others get solid ones in the colors of the app.
  dress(dice) {
    const color = this.color("--die");
    if (!color) {
      return dice.map((die) => ({ ...die, ink: [die.ink, die.ink, die.ink], line: [0, 0, 0] }));
    }
    const first = { color, ink: this.color("--die-ink"), line: this.color("--die-line") };
    const other = {
      color: this.color("--die-two"),
      ink: this.color("--die-two-ink"),
      line: this.color("--die-two-line"),
    };
    return dice.map((die) => {
      const look = String(die.color) === String(dice[0].color) ? first : other;
      return { ...die, ...look, rest: look.color, dim: die.kept ? 1 : 0.4, paper: 1, bold: 2 };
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
      const { look, color, ink, line, rest, dim = 1, paper = 0, bold = 0 } = dice[i];
      const { buffer, count, texture } = this.looks.get(look);
      this.attributes(this.die, buffer, [["position", 3], ["normal", 3], ["uv", 2]]);
      gl.bindTexture(gl.TEXTURE_2D, texture);
      gl.uniform4f(this.die.uniform("spot"), x, y, radius, height);
      gl.uniform4f(this.die.uniform("rotation"), ...rotation);
      gl.uniform3f(this.die.uniform("color"), ...(atRest ? rest : color));
      gl.uniform3f(this.die.uniform("ink"), ...ink);
      gl.uniform3f(this.die.uniform("line"), ...line);
      gl.uniform1f(this.die.uniform("light"), atRest ? dim : 1);
      gl.uniform1f(this.die.uniform("paper"), paper);
      gl.uniform1f(this.die.uniform("bold"), bold);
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
  const { serial, size, dice, frames, step } = rolling;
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
    table.draw(size, dice, between(frames, dice.length, at), rolling.done);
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
      table ??= new Table(document.getElementById("dice-table"));
      rolling = {
        ...thrown,
        dice: table.dress(thrown.dice),
        frames: new Float32Array(bytes(thrown.frames).buffer),
        time: 0,
        before: null,
        skip: false,
        done: false,
      };
      table.clear();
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
