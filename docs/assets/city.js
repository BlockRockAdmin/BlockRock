// BlockRock — volo lento sopra una città in bianco e nero.
// WebGL2 senza dipendenze: la città è generata qui, con un seme fisso.
// Si ferma quando la pagina non è visibile e resta immobile con «riduci movimento».
(() => {
  'use strict';

  const canvas = document.querySelector('.city-canvas');
  if (!canvas) return;
  const gl = canvas.getContext('webgl2', { antialias: true, alpha: false, depth: true, powerPreference: 'low-power' });
  if (!gl) return;

  const compact = window.matchMedia('(max-width: 900px)').matches;
  const still = window.matchMedia('(prefers-reduced-motion: reduce)');

  // ---- La città ------------------------------------------------------------
  const PITCH = 80;            // isolato + strada
  const STREET = 17;           // larghezza della strada
  const LOT = PITCH - STREET;  // lato dell'isolato
  const N = 22;                // isolati per lato della tessera
  const TILE = N * PITCH;      // la città si ripete ogni TILE unità
  const TAU = Math.PI * 2;

  let seed = 0x9e3779b9;
  const rnd = () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const clamp = (v, a, b) => Math.min(b, Math.max(a, v));

  // Densità periodica sulla tessera: due centri alti e quartieri bassi.
  const density = (i, j) => {
    const u = (i / N) * TAU, v = (j / N) * TAU;
    const d = 0.46 + 0.3 * Math.sin(u + 0.7) * Math.cos(v - 1.1)
      + 0.17 * Math.sin(2 * u + v + 2.1) + 0.1 * Math.cos(3 * v - 2 * u + 0.4);
    return clamp(d, 0, 1);
  };

  // Ogni istanza: ancora (x,z) dell'isolato, centro, base, misure, tono, tipo, seme.
  // Tipi: 0 finestre, 1 vetrata, 2 fasce, 3 impianti, 4 marciapiede, 5 luce rossa, 6 parco.
  const data = [];
  const put = (ax, az, x, y, z, sx, sy, sz, tone, kind, s) => {
    data.push(ax, az, x, z, y, sx, sy, sz, tone, kind, s, 0);
  };

  const roof = (ax, az, x, y, z, w, d, h) => {
    const n = compact ? 2 : 3 + Math.floor(rnd() * 4);
    for (let k = 0; k < n; k++) {
      const sx = 2 + rnd() * 3, sz = 2 + rnd() * 3;
      const px = x + (rnd() - 0.5) * Math.max(0, w - sx - 2);
      const pz = z + (rnd() - 0.5) * Math.max(0, d - sz - 2);
      put(ax, az, px, y, pz, sx, 1.2 + rnd() * 2, sz, 0.62 + rnd() * 0.3, 3, rnd());
    }
    if (w > 10 && d > 10) {
      put(ax, az, x + (rnd() - 0.5) * w * 0.4, y, z + (rnd() - 0.5) * d * 0.4,
        4 + rnd() * 4, 3 + rnd() * 2, 4 + rnd() * 3, 0.5 + rnd() * 0.3, 3, rnd());
    }
    if (h < 130 && rnd() < 0.45) {
      const tx = x + (rnd() - 0.5) * w * 0.5, tz = z + (rnd() - 0.5) * d * 0.5;
      put(ax, az, tx, y, tz, 1.2, 2.2, 1.2, 0.3, 3, rnd());
      put(ax, az, tx, y + 2.2, tz, 4, 4.5, 4, 0.42 + rnd() * 0.2, 3, rnd());
    }
    if (h > 170) {
      const mast = 14 + rnd() * 22;
      put(ax, az, x, y, z, 1.3, mast, 1.3, 0.75, 3, rnd());
      put(ax, az, x, y + mast, z, 2.4, 2.4, 2.4, 1, 5, rnd());
    }
    if (h > 120) {
      put(ax, az, x + w * 0.5 - 1.5, y, z + d * 0.5 - 1.5, 2.2, 2.2, 2.2, 1, 5, rnd());
    }
  };

  const building = (ax, az, x, z, w, d, dens) => {
    const s = rnd();
    let h = (10 + 62 * Math.pow(dens, 1.5)) * (0.55 + 0.9 * rnd());
    if (rnd() < 0.03 + 0.45 * dens * dens * dens) h = 110 + 160 * rnd() * (0.4 + 0.6 * dens);
    h = Math.min(h, 240);
    const style = h > 110 ? (rnd() < 0.5 ? 1 : 0) : (rnd() < 0.78 ? 0 : 2);
    const tone = style === 1 ? 0.3 + 0.22 * rnd() : 0.55 + 0.38 * rnd();
    let y = 0, ww = w, dd = d;
    if (h > 80 && rnd() < 0.7) {
      const tiers = rnd() < 0.5 ? 3 : 2;
      let rest = h;
      for (let k = 0; k < tiers; k++) {
        const th = k === tiers - 1 ? rest : rest * (0.42 + 0.22 * rnd());
        put(ax, az, x, y, z, ww, th, dd, tone, style, s);
        y += th; rest -= th;
        if (k < tiers - 1) { ww *= 0.66 + 0.16 * rnd(); dd *= 0.66 + 0.16 * rnd(); }
      }
    } else {
      put(ax, az, x, 0, z, w, h, d, tone, style, s);
      y = h;
    }
    roof(ax, az, x, y, z, ww, dd, h);
  };

  const split = (ax, az, x0, z0, x1, z1, dens, depth) => {
    const w = x1 - x0, d = z1 - z0;
    if (depth < 3 && Math.max(w, d) > 22 && rnd() < 0.8) {
      const t = 0.32 + 0.36 * rnd();
      if (w >= d) {
        const xm = x0 + w * t;
        split(ax, az, x0, z0, xm, z1, dens, depth + 1);
        split(ax, az, xm, z0, x1, z1, dens, depth + 1);
      } else {
        const zm = z0 + d * t;
        split(ax, az, x0, z0, x1, zm, dens, depth + 1);
        split(ax, az, x0, zm, x1, z1, dens, depth + 1);
      }
      return;
    }
    const gap = 0.5 + rnd() * 1.2;
    building(ax, az, (x0 + x1) / 2, (z0 + z1) / 2, w - gap, d - gap, dens);
  };

  for (let i = 0; i < N; i++) {
    for (let j = 0; j < N; j++) {
      const cx = (i + 0.5) * PITCH, cz = (j + 0.5) * PITCH;
      const dens = density(i, j);
      const park = rnd() < 0.09 * (1 - dens) + 0.015;
      put(cx, cz, cx, 0, cz, LOT, 0.35, LOT, park ? 0.3 : 0.5, park ? 6 : 4, rnd());
      if (park) continue;
      const m = LOT / 2 - 2.5;
      split(cx, cz, cx - m, cz - m, cx + m, cz + m, dens, 0);
    }
  }
  const instances = new Float32Array(data);
  const count = instances.length / 12;

  // ---- Shader ----------------------------------------------------------------
  const COMMON = `
    layout(location=0) in vec3 aPos;
    layout(location=1) in vec3 aNor;
    layout(location=2) in vec4 aI0;
    layout(location=3) in vec4 aI1;
    layout(location=4) in vec4 aI2;
    uniform vec2 uCam;
    uniform float uTile;
    vec3 place(out vec3 local, out vec3 size) {
      vec2 a = aI0.xy;
      vec2 off = mod(a - uCam + 0.5 * uTile, uTile) - 0.5 * uTile + uCam - a;
      size = aI1.yzw;
      local = aPos * size;
      return vec3(aI0.z + off.x, aI1.x, aI0.w + off.y) + local;
    }`;

  const VS_SHADOW = `#version 300 es
    ${COMMON}
    uniform mat4 uSun;
    void main() { vec3 l, s; gl_Position = uSun * vec4(place(l, s), 1.0); }`;

  const FS_SHADOW = `#version 300 es
    precision mediump float;
    void main() {}`;

  const VS_CITY = `#version 300 es
    ${COMMON}
    uniform mat4 uView;
    uniform mat4 uSun;
    out vec3 vWorld; out vec3 vNor; out vec3 vLocal; out vec3 vSize; out vec4 vParam; out vec4 vSunPos;
    void main() {
      vec3 local, size;
      vec3 w = place(local, size);
      vWorld = w; vNor = aNor; vLocal = local; vSize = size; vParam = aI2;
      vSunPos = uSun * vec4(w + aNor * 0.9, 1.0);
      gl_Position = uView * vec4(w, 1.0);
    }`;

  const LIGHT = `
    precision highp float;
    precision highp sampler2DShadow;
    uniform sampler2DShadow uShadow;
    uniform vec3 uSunDir;
    uniform vec3 uEye;
    uniform vec2 uFog;
    uniform float uTexel;
    uniform float uTime;
    uniform float uTile;
    out vec4 outColor;
    float hash(vec3 p) {
      p = fract(p * vec3(0.1031, 0.1030, 0.0973));
      p += dot(p, p.yxz + 33.33);
      return fract((p.x + p.y) * p.z);
    }
    float pInt(float x, float lo, float a) { return floor(x) * a + clamp(fract(x) - lo, 0.0, a); }
    float pulse(float x, float lo, float hi) {
      float w = max(fwidth(x), 1e-4);
      float a = hi - lo;
      return (pInt(x + 0.5 * w, lo, a) - pInt(x - 0.5 * w, lo, a)) / w;
    }
    float shadowAt(vec4 sp) {
      vec3 p = sp.xyz / sp.w * 0.5 + 0.5;
      if (p.x < 0.0 || p.x > 1.0 || p.y < 0.0 || p.y > 1.0 || p.z > 1.0) return 1.0;
      float s = 0.0;
      for (int i = -1; i <= 1; i++)
        for (int j = -1; j <= 1; j++)
          s += texture(uShadow, vec3(p.xy + vec2(i, j) * uTexel, p.z - 0.0004));
      return s / 9.0;
    }
    float finish(float c, vec3 world) {
      float f = smoothstep(uFog.x, uFog.y, length(uEye - world));
      c = mix(c, 0.47, f);
      c = c / (1.0 + 0.3 * c);
      return pow(clamp(c, 0.0, 1.0), 1.0 / 1.75);
    }`;

  const FS_CITY = `#version 300 es
    ${LIGHT}
    in vec3 vWorld; in vec3 vNor; in vec3 vLocal; in vec3 vSize; in vec4 vParam; in vec4 vSunPos;
    float trees(vec2 p) {
      vec2 c = floor(p / 5.0);
      float t = 0.0;
      for (int i = -1; i <= 1; i++)
        for (int j = -1; j <= 1; j++) {
          vec2 g = c + vec2(i, j);
          vec2 o = vec2(hash(vec3(mod(g, uTile / 5.0), 1.0)), hash(vec3(mod(g, uTile / 5.0), 2.0)));
          float r = 2.4 + 1.6 * hash(vec3(mod(g, uTile / 5.0), 3.0));
          t = max(t, 1.0 - smoothstep(r * 0.55, r, length(p - (g + o) * 5.0)));
        }
      return t;
    }
    void main() {
      vec3 N = normalize(vNor);
      float tone = vParam.x, kind = vParam.y, s = vParam.z;
      if (kind > 4.5 && kind < 5.5) {
        float on = step(0.5, fract(uTime * 0.7 + s * 7.0));
        outColor = vec4(mix(vec3(0.32, 0.06, 0.09), vec3(1.0, 0.18, 0.28), on), 1.0);
        return;
      }
      float ndl = max(dot(N, uSunDir), 0.0);
      float sh = ndl > 0.0 ? shadowAt(vSunPos) : 0.0;
      float alb = tone, glass = 0.0;
      if (N.y > 0.5) {
        vec2 q = vLocal.xz + vSize.xz * 0.5;
        alb = tone * (0.86 + 0.14 * hash(vec3(floor(q / 3.0), s * 50.0)));
        if (kind > 5.5) {
          vec2 p = mod(vWorld.xz, uTile);
          alb = mix(0.36, 0.1, trees(p));
        } else if (kind > 3.5) {
          alb = 0.46;
        }
      } else if (kind < 2.5) {
        float u = abs(N.x) > 0.5 ? vLocal.z + 0.5 * vSize.z : vLocal.x + 0.5 * vSize.x;
        float y = vWorld.y;
        if (kind < 0.5) {
          float fu = u / 3.3, fv = y / 3.9;
          float win = pulse(fu, 0.2, 0.8) * pulse(fv, 0.32, 0.86);
          float near = 1.0 - smoothstep(0.25, 0.7, max(fwidth(fu), fwidth(fv)));
          float r = hash(vec3(floor(fu), floor(fv), s * 97.0));
          alb = mix(tone, 0.14 + 0.24 * r * near, win * 0.92);
          glass = win;
        } else if (kind < 1.5) {
          float fu = u / 2.7, fv = y / 3.9;
          float pane = pulse(fu, 0.07, 1.0) * pulse(fv, 0.1, 1.0);
          float r = hash(vec3(floor(fu * 0.34), floor(fv), s * 13.0));
          alb = mix(min(tone + 0.3, 0.9), 0.17 + 0.12 * r, pane);
          glass = pane;
        } else {
          float band = pulse(y / 3.9, 0.36, 0.9);
          alb = mix(tone, 0.16, band * 0.9);
          glass = band;
        }
      }
      float ao = mix(0.5, 1.0, smoothstep(0.0, 28.0, vWorld.y));
      ao *= mix(0.72, 1.0, smoothstep(0.0, 2.5, vLocal.y + (N.y > 0.5 ? 3.0 : 0.0)));
      vec3 V = normalize(uEye - vWorld);
      float spec = pow(max(dot(reflect(-V, N), uSunDir), 0.0), 36.0) * sh;
      float fres = pow(1.0 - max(dot(N, V), 0.0), 4.0);
      float sky = 0.6 + 0.4 * N.y;
      float c = alb * (0.17 * sky * ao + 1.15 * ndl * sh) + glass * (0.12 * fres + 0.55 * spec);
      outColor = vec4(vec3(finish(c, vWorld)), 1.0);
    }`;

  const VS_GROUND = `#version 300 es
    layout(location=0) in vec2 aQuad;
    uniform mat4 uView;
    uniform mat4 uSun;
    uniform vec2 uCam;
    out vec3 vWorld; out vec4 vSunPos;
    void main() {
      vec3 w = vec3(uCam.x + aQuad.x * 1400.0, 0.0, uCam.y + aQuad.y * 1400.0);
      vWorld = w;
      vSunPos = uSun * vec4(w + vec3(0.0, 0.9, 0.0), 1.0);
      gl_Position = uView * vec4(w, 1.0);
    }`;

  const FS_GROUND = `#version 300 es
    ${LIGHT}
    in vec3 vWorld; in vec4 vSunPos;
    uniform float uPitch;
    uniform float uStreet;
    float line(float d, float hw) {
      float w = max(fwidth(d), 1e-4);
      return clamp((hw - abs(d)) / w + 0.5, 0.0, 1.0) * min(1.0, 2.0 * hw / w);
    }
    void main() {
      vec2 p = mod(vWorld.xz, uTile);
      vec2 q = p - uPitch * floor(p / uPitch + 0.5);
      float half_ = uStreet * 0.5;
      float alb = 0.15 + 0.035 * hash(vec3(floor(p / 2.0), 7.0));
      float crossing = step(abs(q.x), half_) * step(abs(q.y), half_);
      float dashZ = pulse(p.y / 9.0, 0.0, 0.55), dashX = pulse(p.x / 9.0, 0.0, 0.55);
      float mark = line(q.x, 0.22) * dashZ * (1.0 - step(abs(q.y), half_ + 1.0));
      mark = max(mark, line(q.y, 0.22) * dashX * (1.0 - step(abs(q.x), half_ + 1.0)));
      float zebraZ = step(abs(q.x), half_ - 1.0) * step(half_ + 0.8, abs(q.y)) * step(abs(q.y), half_ + 4.0);
      float zebraX = step(abs(q.y), half_ - 1.0) * step(half_ + 0.8, abs(q.x)) * step(abs(q.x), half_ + 4.0);
      mark = max(mark, zebraZ * pulse(q.x / 1.5, 0.0, 0.5));
      mark = max(mark, zebraX * pulse(q.y / 1.5, 0.0, 0.5));
      alb = mix(alb, 0.62, mark * (1.0 - crossing) * 0.8);
      float sh = shadowAt(vSunPos);
      float c = alb * (0.17 + 1.15 * uSunDir.y * sh);
      outColor = vec4(vec3(finish(c, vWorld)), 1.0);
    }`;

  const compile = (type, src) => {
    const sh = gl.createShader(type);
    gl.shaderSource(sh, src);
    gl.compileShader(sh);
    if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(sh) || 'shader');
    return sh;
  };
  const program = (vs, fs) => {
    const p = gl.createProgram();
    gl.attachShader(p, compile(gl.VERTEX_SHADER, vs));
    gl.attachShader(p, compile(gl.FRAGMENT_SHADER, fs));
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p) || 'link');
    const u = {};
    const n = gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS);
    for (let i = 0; i < n; i++) {
      const name = gl.getActiveUniform(p, i).name;
      u[name] = gl.getUniformLocation(p, name);
    }
    return { p, u };
  };

  let shadowProg, cityProg, groundProg;
  try {
    shadowProg = program(VS_SHADOW, FS_SHADOW);
    cityProg = program(VS_CITY, FS_CITY);
    groundProg = program(VS_GROUND, FS_GROUND);
  } catch (err) {
    console.warn('BlockRock città:', err);
    return;
  }

  // ---- Geometria -------------------------------------------------------------
  const cube = () => {
    const out = [];
    const faces = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, 0, 1], [0, 0, -1]];
    for (const n of faces) {
      const a = n[0] ? [0, 1, 0] : [1, 0, 0];
      const b = [n[1] * a[2] - n[2] * a[1], n[2] * a[0] - n[0] * a[2], n[0] * a[1] - n[1] * a[0]];
      const c = (su, sv) => [0, 1, 2].map((k) => 0.5 * n[k] + 0.5 * su * a[k] + 0.5 * sv * b[k]);
      const v = [c(-1, -1), c(1, -1), c(1, 1), c(-1, 1)];
      for (const i of [0, 1, 2, 0, 2, 3]) out.push(v[i][0], v[i][1] + 0.5, v[i][2], n[0], n[1], n[2]);
    }
    return new Float32Array(out);
  };
  const cubeData = cube();
  const cubeVerts = cubeData.length / 6;

  const cityVao = gl.createVertexArray();
  gl.bindVertexArray(cityVao);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, cubeData, gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 3, gl.FLOAT, false, 24, 0);
  gl.enableVertexAttribArray(1);
  gl.vertexAttribPointer(1, 3, gl.FLOAT, false, 24, 12);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, instances, gl.STATIC_DRAW);
  for (let k = 0; k < 3; k++) {
    gl.enableVertexAttribArray(2 + k);
    gl.vertexAttribPointer(2 + k, 4, gl.FLOAT, false, 48, k * 16);
    gl.vertexAttribDivisor(2 + k, 1);
  }

  const groundVao = gl.createVertexArray();
  gl.bindVertexArray(groundVao);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, -1, 1, 1, 1, -1, -1, 1, 1, 1, -1]), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 8, 0);
  gl.bindVertexArray(null);

  // ---- Mappa delle ombre -----------------------------------------------------
  const SHADOW = compact ? 1024 : 2048;
  const SHADOW_HALF = 760;
  const shadowTex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, shadowTex);
  gl.texStorage2D(gl.TEXTURE_2D, 1, gl.DEPTH_COMPONENT24, SHADOW, SHADOW);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_COMPARE_MODE, gl.COMPARE_REF_TO_TEXTURE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_COMPARE_FUNC, gl.LEQUAL);
  const shadowFbo = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, shadowFbo);
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.TEXTURE_2D, shadowTex, 0);
  gl.drawBuffers([gl.NONE]);
  gl.readBuffer(gl.NONE);
  gl.bindFramebuffer(gl.FRAMEBUFFER, null);

  // ---- Matrici ---------------------------------------------------------------
  const sub = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
  const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
  const norm = (a) => { const l = Math.hypot(a[0], a[1], a[2]); return [a[0] / l, a[1] / l, a[2] / l]; };
  const mul = (a, b) => {
    const o = new Float32Array(16);
    for (let c = 0; c < 4; c++)
      for (let r = 0; r < 4; r++)
        o[c * 4 + r] = a[r] * b[c * 4] + a[4 + r] * b[c * 4 + 1] + a[8 + r] * b[c * 4 + 2] + a[12 + r] * b[c * 4 + 3];
    return o;
  };
  const lookAt = (eye, target, up) => {
    const z = norm(sub(eye, target)), x = norm(cross(up, z)), y = cross(z, x);
    return new Float32Array([x[0], y[0], z[0], 0, x[1], y[1], z[1], 0, x[2], y[2], z[2], 0,
      -dot(x, eye), -dot(y, eye), -dot(z, eye), 1]);
  };
  const perspective = (fovy, aspect, near, far) => {
    const f = 1 / Math.tan(fovy / 2), nf = 1 / (near - far);
    return new Float32Array([f / aspect, 0, 0, 0, 0, f, 0, 0, 0, 0, (far + near) * nf, -1, 0, 0, 2 * far * near * nf, 0]);
  };
  const ortho = (l, r, b, t, n, f) => new Float32Array([2 / (r - l), 0, 0, 0, 0, 2 / (t - b), 0, 0, 0, 0, -2 / (f - n), 0,
    -(r + l) / (r - l), -(t + b) / (t - b), -(f + n) / (f - n), 1]);

  const SUN = norm([-0.3, 0.55, -0.78]);
  const sunZ = SUN, sunX = norm(cross([0, 1, 0], sunZ)), sunY = cross(sunZ, sunX);
  const sunProj = ortho(-SHADOW_HALF, SHADOW_HALF, -SHADOW_HALF, SHADOW_HALF, 10, 2600);
  const texelWorld = (2 * SHADOW_HALF) / SHADOW;

  // ---- Volo ------------------------------------------------------------------
  const cam = { x: 7.3 * PITCH, z: 15.6 * PITCH, heading: 0.46 };
  let elapsed = 0;

  const view = (t) => {
    const heading = cam.heading + 0.16 * Math.sin(t * 0.031) + 0.05 * Math.sin(t * 0.083);
    const height = 345 + 26 * Math.sin(t * 0.047);
    const tilt = 0.93 + 0.05 * Math.sin(t * 0.039);
    const fx = Math.sin(heading), fz = -Math.cos(heading);
    const eye = [cam.x, height, cam.z];
    const ahead = [fx * Math.cos(tilt), -Math.sin(tilt), fz * Math.cos(tilt)];
    const roll = 0.025 * Math.sin(t * 0.06);
    const up = norm([Math.cos(heading) * roll, 1, Math.sin(heading) * roll]);
    const target = [eye[0] + ahead[0], eye[1] + ahead[1], eye[2] + ahead[2]];
    const focus = [cam.x + fx * 380, 0, cam.z + fz * 380];
    return { eye, target, up, focus, fx, fz };
  };

  let width = 0, height = 0;
  const resize = () => {
    const dpr = Math.min(window.devicePixelRatio || 1, compact ? 1.25 : 1.5);
    const w = Math.max(1, Math.round(canvas.clientWidth * dpr));
    const h = Math.max(1, Math.round(canvas.clientHeight * dpr));
    if (w !== width || h !== height) { width = canvas.width = w; height = canvas.height = h; }
  };

  const draw = () => {
    resize();
    const v = view(elapsed);
    const aspect = width / height;
    const fov = aspect < 1 ? 0.95 : 0.78;
    const viewProj = mul(perspective(fov, aspect, 4, 2200), lookAt(v.eye, v.target, v.up));

    // Ombre: finestra fissa nell'orientamento del sole, spostata a passi di texel.
    const a = dot(v.focus, sunX), b = dot(v.focus, sunY);
    const da = Math.round(a / texelWorld) * texelWorld - a, db = Math.round(b / texelWorld) * texelWorld - b;
    const f = [v.focus[0] + sunX[0] * da + sunY[0] * db, v.focus[1] + sunX[1] * da + sunY[1] * db,
      v.focus[2] + sunX[2] * da + sunY[2] * db];
    const sunEye = [f[0] + SUN[0] * 1200, f[1] + SUN[1] * 1200, f[2] + SUN[2] * 1200];
    const sunMat = mul(sunProj, lookAt(sunEye, f, [0, 1, 0]));

    gl.enable(gl.DEPTH_TEST);
    gl.enable(gl.CULL_FACE);

    gl.bindFramebuffer(gl.FRAMEBUFFER, shadowFbo);
    gl.viewport(0, 0, SHADOW, SHADOW);
    gl.clear(gl.DEPTH_BUFFER_BIT);
    gl.enable(gl.POLYGON_OFFSET_FILL);
    gl.polygonOffset(2, 4);
    gl.useProgram(shadowProg.p);
    gl.uniformMatrix4fv(shadowProg.u.uSun, false, sunMat);
    gl.uniform2f(shadowProg.u.uCam, cam.x, cam.z);
    gl.uniform1f(shadowProg.u.uTile, TILE);
    gl.bindVertexArray(cityVao);
    gl.drawArraysInstanced(gl.TRIANGLES, 0, cubeVerts, count);
    gl.disable(gl.POLYGON_OFFSET_FILL);

    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
    gl.viewport(0, 0, width, height);
    gl.clearColor(0.6, 0.6, 0.6, 1);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, shadowTex);

    const shared = (pr) => {
      gl.useProgram(pr.p);
      gl.uniformMatrix4fv(pr.u.uView, false, viewProj);
      gl.uniformMatrix4fv(pr.u.uSun, false, sunMat);
      gl.uniform2f(pr.u.uCam, cam.x, cam.z);
      gl.uniform1f(pr.u.uTile, TILE);
      gl.uniform1i(pr.u.uShadow, 0);
      gl.uniform3fv(pr.u.uSunDir, SUN);
      gl.uniform3fv(pr.u.uEye, v.eye);
      gl.uniform2f(pr.u.uFog, 420, 1150);
      gl.uniform1f(pr.u.uTexel, 1 / SHADOW);
      gl.uniform1f(pr.u.uTime, elapsed);
    };

    shared(groundProg);
    gl.uniform1f(groundProg.u.uPitch, PITCH);
    gl.uniform1f(groundProg.u.uStreet, STREET);
    gl.bindVertexArray(groundVao);
    gl.drawArrays(gl.TRIANGLES, 0, 6);

    shared(cityProg);
    gl.bindVertexArray(cityVao);
    gl.drawArraysInstanced(gl.TRIANGLES, 0, cubeVerts, count);
    gl.bindVertexArray(null);
  };

  // ---- Ciclo -----------------------------------------------------------------
  const SPEED = 15;
  let last = 0, frame = 0, onScreen = true;

  const advance = (dt) => {
    elapsed += dt;
    const v = view(elapsed);
    cam.x = ((cam.x + v.fx * SPEED * dt) % TILE + TILE) % TILE;
    cam.z = ((cam.z + v.fz * SPEED * dt) % TILE + TILE) % TILE;
  };

  const tick = (now) => {
    frame = 0;
    const dt = last ? Math.min((now - last) / 1000, 0.1) : 0;
    last = now;
    advance(dt);
    draw();
    schedule();
  };
  const schedule = () => {
    if (!frame && onScreen && !document.hidden && !still.matches) frame = requestAnimationFrame(tick);
  };
  const stop = () => { if (frame) cancelAnimationFrame(frame); frame = 0; last = 0; };

  if ('IntersectionObserver' in window) {
    new IntersectionObserver((entries) => {
      onScreen = entries[entries.length - 1].isIntersecting;
      if (onScreen) schedule(); else stop();
    }).observe(canvas);
  }
  document.addEventListener('visibilitychange', () => { if (document.hidden) stop(); else schedule(); });
  still.addEventListener('change', () => { if (still.matches) { stop(); draw(); } else schedule(); });
  if ('ResizeObserver' in window) new ResizeObserver(() => { if (!frame) draw(); }).observe(canvas);
  canvas.addEventListener('webglcontextlost', (e) => { e.preventDefault(); stop(); canvas.classList.remove('ready'); });

  // Test e anteprime: ?volo=<secondi> mostra un fotogramma fermo a quel momento.
  const at = new URLSearchParams(location.search).get('volo');
  if (at !== null && Number.isFinite(Number(at))) {
    for (let t = 0; t < Number(at); t += 0.1) advance(0.1);
    draw();
    canvas.classList.add('ready');
    document.documentElement.dataset.city = String(count);
    return;
  }

  draw();
  canvas.classList.add('ready');
  document.documentElement.dataset.city = String(count);
  schedule();
})();
