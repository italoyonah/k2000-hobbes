/**
 * Verbatim JavaScript port of Nitzotz `addons/addon-webgl/src/CrtRenderer.ts`.
 *
 * Same-context, no-readback CRT pipeline. Persistent state is one RGB texel per
 * physical triad/slot row. All visible light comes from that single emitter lattice:
 *   source (unified signal canvas) -> EMISSION (ping-pong RGBA16F history,
 *   3-subpixel triad excitation, pow(decay, vec3(0.9, 1.0, 1.25))) ->
 *   PHOSPHORS (physical slot mask + scanlines) -> DOWNSAMPLE (2-level tent
 *   bloom pyramid) -> COMPOSITE (linear blend, exposure, hue-preserving shoulder,
 *   sRGB encode).
 */

const VERTEX = `#version 300 es
precision highp float;
out vec2 uv;
void main() {
  vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
  uv = p;
  gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}`;

const SCENE_VERTEX = `#version 300 es
precision highp float;
uniform vec4 rectangle;
out vec2 uv;
void main() {
  vec2 corner = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
  vec2 p = rectangle.xy + corner * rectangle.zw;
  uv = corner;
  gl_Position = vec4(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0);
}`;

const SCENE_FRAGMENT = `#version 300 es
precision highp float;
in vec2 uv;
uniform sampler2D source;
out vec4 result;
void main() { result = texture(source, uv); }
`;

const FRAGMENT_HEADER = `#version 300 es
precision highp float;
in vec2 uv;
out vec4 result;
uniform sampler2D source;
vec3 linearize(vec3 c) {
  return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(vec3(0.04045), c));
}
vec3 encode(vec3 c) {
  return mix(c * 12.92, 1.055 * pow(max(c, vec3(0.0)), vec3(1.0 / 2.4)) - 0.055, step(vec3(0.0031308), c));
}
`;

const EMISSION = FRAGMENT_HEADER + `
uniform sampler2D history;
uniform float decay;
uniform float rows;
uniform float phosphorPitch;
uniform int regionCount;
uniform vec4 regionBounds[8];
uniform vec3 regionColor[8];
vec4 sourceLight(vec2 position) {
  ivec2 size = textureSize(source, 0);
  ivec2 pixel = clamp(ivec2(floor(position)), ivec2(0), size - 1);
  vec4 sampleValue = texelFetch(source, pixel, 0);
  return vec4(linearize(sampleValue.rgb), sampleValue.a);
}
vec4 excitation(vec2 center, vec2 footprint) {
  vec2 d = footprint * 0.25;
  // Decode each sample before integrating the signal under this emitter.
  return (sourceLight(center + vec2(-d.x, -d.y))
    + sourceLight(center + vec2(d.x, -d.y))
    + sourceLight(center + vec2(-d.x, d.y))
    + sourceLight(center + vec2(d.x, d.y))) * 0.25;
}
void main() {
  ivec2 emitter = ivec2(gl_FragCoord.xy);
  float pitch = phosphorPitch;
  float periodY = pitch * 0.85;
  float stagger = mod(float(emitter.x), 2.0) * periodY * 0.5;
  float centerY = (float(emitter.y) + 0.5) * periodY - stagger;
  float left = float(emitter.x) * pitch;
  vec2 footprint = vec2(pitch / 3.0, periodY);
  // Each channel has its own spatial excitation, stored in one history texel
  // for each triad/slot row. This is the display state, not a blurred image.
  vec4 r = excitation(vec2(left + pitch / 6.0, centerY), footprint);
  vec4 g = excitation(vec2(left + pitch / 2.0, centerY), footprint);
  vec4 b = excitation(vec2(left + pitch * 5.0 / 6.0, centerY), footprint);
  vec3 energy = vec3(r.r, g.g, b.b);
  float row = (1.0 - centerY / float(textureSize(source, 0).y)) * rows;
  vec3 accent = vec3(0.0);
  for (int i = 0; i < 8; i++) {
    if (i >= regionCount) break;
    float inside = step(regionBounds[i].x, row) * (1.0 - step(regionBounds[i].y + 1.0, row));
    accent += regionColor[i] * regionBounds[i].z * inside;
  }
  energy += accent * max(energy.r, max(energy.g, energy.b)) * 0.32;
  vec4 previous = texelFetch(history, emitter, 0);
  // Independent phosphor decay rates, evaluated in wall-clock time.
  vec3 retention = pow(vec3(decay), vec3(0.9, 1.0, 1.25));
  result = vec4(max(energy, previous.rgb * retention), max(max(r.a, max(g.a, b.a)), previous.a * decay));
}`;

const PHOSPHORS = FRAGMENT_HEADER + `
uniform float phosphorPitch;
uniform float mask;
uniform float scanlines;
float phosphorSlot(vec2 position, float channel) {
  float pitch = phosphorPitch;
  vec2 p = position - vec2((channel + 0.5) * pitch / 3.0, pitch * 0.85 * 0.5);
  // Mask changes the physical fill factor. There is no unmasked source branch.
  float radius = pitch * 0.10;
  vec2 halfSize = pitch * vec2(mix(0.164, 0.115, mask), mix(0.415, 0.34, mask));
  vec2 q = abs(p) - (halfSize - radius);
  float distance = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
  float aa = max(fwidth(distance) * 0.5, 0.35);
  return 1.0 - smoothstep(-aa, aa, distance);
}
void main() {
  float pitch = phosphorPitch;
  float periodY = pitch * 0.85;
  float column = floor(gl_FragCoord.x / pitch);
  float shiftedY = gl_FragCoord.y + mod(column, 2.0) * periodY * 0.5;
  ivec2 emitter = ivec2(column, floor(shiftedY / periodY));
  emitter = clamp(emitter, ivec2(0), textureSize(source, 0) - 1);
  vec4 energy = texelFetch(source, emitter, 0);
  vec2 local = vec2(mod(gl_FragCoord.x, pitch), mod(shiftedY, periodY));
  vec3 shape = vec3(phosphorSlot(local, 0.0), phosphorSlot(local, 1.0), phosphorSlot(local, 2.0));
  float beam = 1.0 - scanlines * (0.5 + 0.5 * cos((gl_FragCoord.y - 0.5) * 3.14159265));
  // A channel occupies roughly a third of its triad. Compensate emission for
  // its area before optical diffusion, retaining HDR energy until the display.
  vec3 emitted = energy.rgb * shape * mix(2.4, 3.6, mask) * beam;
  result = vec4(emitted, energy.a);
}`;

const DOWNSAMPLE = FRAGMENT_HEADER + `
uniform vec2 texel;
void main() {
  // A separable-equivalent tent at each pyramid level creates a small optical
  // core and a broad halo without a full-resolution blur or CPU readback.
  vec3 c = texture(source, uv).rgb * 0.25;
  c += texture(source, uv + texel * vec2(-1.0, -1.0)).rgb * 0.0625;
  c += texture(source, uv + texel * vec2( 1.0, -1.0)).rgb * 0.0625;
  c += texture(source, uv + texel * vec2(-1.0,  1.0)).rgb * 0.0625;
  c += texture(source, uv + texel * vec2( 1.0,  1.0)).rgb * 0.0625;
  c += texture(source, uv + texel * vec2(-1.0, 0.0)).rgb * 0.125;
  c += texture(source, uv + texel * vec2( 1.0, 0.0)).rgb * 0.125;
  c += texture(source, uv + texel * vec2(0.0, -1.0)).rgb * 0.125;
  c += texture(source, uv + texel * vec2(0.0,  1.0)).rgb * 0.125;
  result = vec4(c, 1.0);
}`;

const COMPOSITE = FRAGMENT_HEADER + `
uniform sampler2D nearBloom;
uniform sampler2D farBloom;
uniform vec4 controls;
uniform float exposure;
uniform float curvature;
uniform float aspect;
uniform bool spherical;
void main() {
  vec2 p = uv * 2.0 - 1.0;
  vec2 signalUv = uv;
  float glassCoverage = 1.0;
  float signalCoverage = 1.0;
  if (curvature > 0.0) {
    vec2 glassPosition;
    if (spherical) {
      vec2 physical = p * vec2(aspect, 1.0);
      float radius = inversesqrt(curvature);
      float distance = length(physical);
      float arcScale = distance > 0.00001 ? radius * asin(min(distance / radius, 0.999)) / distance : 1.0;
      glassPosition = physical * arcScale / vec2(aspect, 1.0);
    } else {
      glassPosition = p * (1.0 + curvature * dot(p, p));
    }
    float radius = curvature * 0.5;
    vec2 corner = abs(glassPosition) - vec2(1.0 - radius);
    float edgeDistance = length(max(corner, vec2(0.0))) + min(max(corner.x, corner.y), 0.0) - radius;
    float aa = max(fwidth(edgeDistance), 0.00001);
    glassCoverage = 1.0 - smoothstep(-aa, aa, edgeDistance);
    signalUv = glassPosition / (spherical ? 1.0 : (1.0 - curvature * 0.32)) * 0.5 + 0.5;
    signalCoverage = step(0.0, signalUv.x) * step(signalUv.x, 1.0)
      * step(0.0, signalUv.y) * step(signalUv.y, 1.0);
  }
  // Both the sharp light and diffusion originate in the same emitter lattice.
  vec4 emitted = texture(source, signalUv);
  vec3 c = emitted.rgb;
  c += (texture(nearBloom, signalUv).rgb * 0.25 + texture(farBloom, signalUv).rgb * 0.19) * controls.x;
  c *= signalCoverage;
  float glass = 1.0 - controls.w * pow(clamp(dot(p, p) * 0.5, 0.0, 1.0), 1.7);
  c *= exposure * glass;
  // Compress the peak once, scaling all channels together to preserve hue.
  // The shoulder is identity below 0.85 and smoothly approaches display white.
  float peak = max(c.r, max(c.g, c.b));
  float mappedPeak = peak <= 0.85 ? peak : 0.85 + 0.15 * (1.0 - exp(-(peak - 0.85) / 0.15));
  c *= mappedPeak / max(peak, 0.00001);
  result = vec4(encode(max(c, 0.0)) * glassCoverage, mix(1.0, emitted.a, signalCoverage) * glassCoverage);
}`;

function bounded(value, fallback, min, max) {
  return value === undefined || !Number.isFinite(value) ? fallback : Math.max(min, Math.min(max, value));
}

export class CrtRenderer {
  constructor(gl, options = {}) {
    this._gl = gl;
    this._options = this._normalize(options);
    this._floatColorBuffer = !!gl.getExtension("EXT_color_buffer_float");
    this._source = undefined;
    this._emitted = undefined;
    this._allocatedPitch = 0;
    this._history = [];
    this._bloom = [];
    this._historyIndex = 0;
    this._lastTime = 0;
    this._settleUntil = 0;
    this._hasFrame = false;
    this._disposed = false;
    this._frameCount = 0;
    this._sceneUploads = 0;
    this._sceneSource = undefined;
    this._sceneTexture = undefined;
    this._sceneDirty = false;
    this._sceneWidth = 0;
    this._sceneHeight = 0;
    this._sceneViewport = { x: 0, y: 0, width: 1, height: 1 };
    this._lastFrameMs = 0;
    this._meanFrameMs = 0;
    this._regions = [];

    const programs = [];
    try {
      programs.push((this._scene = this._program(SCENE_FRAGMENT, SCENE_VERTEX)));
      programs.push((this._emission = this._program(EMISSION)));
      programs.push((this._phosphors = this._program(PHOSPHORS)));
      programs.push((this._downsample = this._program(DOWNSAMPLE)));
      programs.push((this._composite = this._program(COMPOSITE)));
      const vao = gl.createVertexArray();
      if (!vao) throw new Error("CRT vertex array allocation failed");
      this._vao = vao;
    } catch (error) {
      for (const pass of programs) gl.deleteProgram(pass.program);
      throw error;
    }
  }

  _normalize(options) {
    return {
      enabled: options.enabled ?? true,
      bloom: bounded(options.bloom, 0.95, 0, 2),
      persistence: bounded(options.persistence, 45, 0, 240),
      scanlines: bounded(options.scanlines, 0.12, 0, 1),
      mask: bounded(options.mask, 0.52, 0, 1),
      phosphorPitch: bounded(options.phosphorPitch, 3, 3, 12),
      vignette: bounded(options.vignette, 0, 0, 1),
      exposure: bounded(options.exposure, 1.18, 0.5, 2),
      curvature: bounded(options.curvature, 0, 0, 0.25),
      geometry: options.geometry === "sphere" ? "sphere" : "barrel",
    };
  }

  get options() {
    return this._options;
  }

  get diagnostics() {
    const targets = [
      ...(this._source ? [this._source] : []),
      ...(this._emitted ? [this._emitted] : []),
      ...this._history,
      ...this._bloom,
    ];
    return {
      width: this._source?.width ?? 0,
      height: this._source?.height ?? 0,
      frameCount: this._frameCount,
      lastFrameMs: this._lastFrameMs,
      meanFrameMs: this._meanFrameMs,
      sceneUploads: this._sceneUploads,
      emitterColumns: this._history[0]?.width ?? 0,
      emitterRows: this._history[0]?.height ?? 0,
      estimatedTextureBytes:
        targets.reduce((sum, t) => sum + t.width * t.height * t.bytesPerPixel, 0) +
        this._sceneWidth * this._sceneHeight * 4,
      bloomFormat: this._history[0]?.bytesPerPixel === 8 ? "rgba16f" : "rgba8",
      options: { ...this._options },
    };
  }

  clearHistory() {
    this._lastTime = 0;
    this._settleUntil = 0;
    const gl = this._gl;
    gl.clearColor(0, 0, 0, 0);
    for (const target of this._history) {
      gl.bindFramebuffer(gl.FRAMEBUFFER, target.framebuffer);
      gl.clear(gl.COLOR_BUFFER_BIT);
    }
    gl.bindFramebuffer(gl.FRAMEBUFFER, null);
  }

  setOptions(options) {
    this._options = this._normalize({ ...this._options, ...options });
  }

  setRegions(regions) {
    this._regions = (regions || [])
      .filter((r) => Number.isFinite(r.startRow) && Number.isFinite(r.endRow) && r.endRow >= r.startRow)
      .slice(0, 8)
      .map((r) => ({
        startRow: Math.max(0, Math.floor(r.startRow)),
        endRow: Math.max(0, Math.floor(r.endRow)),
        color: r.color.map((c) => bounded(c, 0, 0, 1)),
        intensity: bounded(r.intensity, 0, 0, 2),
      }));
  }

  setScene(source, viewport) {
    this._sceneSource = source;
    const x = bounded(viewport?.x, 0, 0, 1);
    const y = bounded(viewport?.y, 0, 0, 1);
    this._sceneViewport = {
      x,
      y,
      width: bounded(viewport?.width, 1 - x, 0, 1 - x),
      height: bounded(viewport?.height, 1 - y, 0, 1 - y),
    };
    this._sceneDirty = !!source;
    if (!source) {
      this._gl.deleteTexture(this._sceneTexture ?? null);
      this._sceneTexture = undefined;
      this._sceneWidth = this._sceneHeight = 0;
    }
  }

  drawScene() {
    const source = this._sceneSource;
    if (this._disposed || !source || !source.width || !source.height || this._gl.isContextLost()) return;
    const gl = this._gl;
    gl.activeTexture(gl.TEXTURE0);
    if (!this._sceneTexture) {
      this._sceneTexture = gl.createTexture() ?? undefined;
      if (!this._sceneTexture) throw new Error("CRT scene texture allocation failed");
      gl.bindTexture(gl.TEXTURE_2D, this._sceneTexture);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    } else {
      gl.bindTexture(gl.TEXTURE_2D, this._sceneTexture);
    }
    if (this._sceneDirty || this._sceneWidth !== source.width || this._sceneHeight !== source.height) {
      gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, false);
      gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
      if (this._sceneWidth === source.width && this._sceneHeight === source.height) {
        gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, gl.RGBA, gl.UNSIGNED_BYTE, source);
      } else {
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, source);
      }
      this._sceneWidth = source.width;
      this._sceneHeight = source.height;
      this._sceneDirty = false;
      this._sceneUploads++;
    }
    gl.useProgram(this._scene.program);
    gl.bindVertexArray(this._vao);
    gl.disable(gl.BLEND);
    gl.uniform1i(this._uniform(this._scene, "source"), 0);
    const r = this._sceneViewport;
    gl.uniform4f(this._uniform(this._scene, "rectangle"), r.x, r.y, r.width, r.height);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    gl.bindVertexArray(null);
  }

  resize(width, height) {
    if (
      this._disposed ||
      width < 1 ||
      height < 1 ||
      (this._source?.width === width &&
        this._source.height === height &&
        this._allocatedPitch === this._options.phosphorPitch)
    ) {
      return;
    }
    const gl = this._gl;
    this._deleteTargets();
    try {
      this._source = this._target(width, height);
      this._emitted = this._target(width, height, true);
      this._allocatedPitch = this._options.phosphorPitch;
      const columns = Math.ceil(width / this._allocatedPitch);
      const slotRows = Math.ceil(height / (this._allocatedPitch * 0.85)) + 1;
      this._history.push(this._target(columns, slotRows, true));
      this._history.push(this._target(columns, slotRows, true));
      const scale = Math.min(0.5, 1024 / Math.max(width, height));
      const w = Math.max(1, Math.ceil(width * scale));
      const h = Math.max(1, Math.ceil(height * scale));
      this._bloom.push(this._target(Math.max(1, w >> 1), Math.max(1, h >> 1), true));
      this._bloom.push(this._target(Math.max(1, w >> 2), Math.max(1, h >> 2), true));
    } catch (error) {
      this._deleteTargets();
      throw error;
    } finally {
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
      gl.viewport(0, 0, width, height);
    }
    this._hasFrame = false;
    this._lastTime = 0;
  }

  /**
   * Fast path for full-viewport 2D signal canvas: uploads directly into
   * `this._source.texture` with UNPACK_FLIP_Y_WEBGL=true, avoiding an extra
   * full-resolution texture allocation (~16 MB VRAM) and full-screen copy pass.
   */
  uploadSignal(source) {
    if (this._disposed || !source || !source.width || !source.height || this._gl.isContextLost()) return;
    const gl = this._gl;
    this.resize(gl.drawingBufferWidth, gl.drawingBufferHeight);
    if (!this._source) return;
    if (source.width !== this._source.width || source.height !== this._source.height) {
      this.beginFrame();
      this.setScene(source);
      this.drawScene();
      return;
    }
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this._source.texture);
    gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, true);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, gl.RGBA, gl.UNSIGNED_BYTE, source);
    gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, false);
    this._sceneUploads++;
  }

  /**
   * Fast path for full-viewport 2D signal canvas: uploads directly into
   * `this._source.texture` with UNPACK_FLIP_Y_WEBGL=true, avoiding an extra
   * full-resolution texture allocation (~16 MB VRAM) and full-screen copy pass.
   */
  uploadSignal(source) {
    if (this._disposed || !source || !source.width || !source.height || this._gl.isContextLost()) return;
    const gl = this._gl;
    this.resize(gl.drawingBufferWidth, gl.drawingBufferHeight);
    if (!this._source) return;
    if (source.width !== this._source.width || source.height !== this._source.height) {
      this.beginFrame();
      this.setScene(source);
      this.drawScene();
      return;
    }
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this._source.texture);
    gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, true);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, gl.RGBA, gl.UNSIGNED_BYTE, source);
    gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, false);
    this._sceneUploads++;
  }

  /**
   * Fast path for full-viewport 2D signal canvas: uploads directly into
   * `this._source.texture` with UNPACK_FLIP_Y_WEBGL=true, avoiding an extra
   * full-resolution texture allocation (~16 MB VRAM) and full-screen copy pass.
   */
  uploadSignal(source) {
    if (this._disposed || !source || !source.width || !source.height || this._gl.isContextLost()) return;
    const gl = this._gl;
    this.resize(gl.drawingBufferWidth, gl.drawingBufferHeight);
    if (!this._source) return;
    if (source.width !== this._source.width || source.height !== this._source.height) {
      this.beginFrame();
      this.setScene(source);
      this.drawScene();
      return;
    }
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, this._source.texture);
    gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, true);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, gl.RGBA, gl.UNSIGNED_BYTE, source);
    gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, false);
    this._sceneUploads++;
  }

  beginFrame() {
    const gl = this._gl;
    this.resize(gl.drawingBufferWidth, gl.drawingBufferHeight);
    gl.bindFramebuffer(gl.FRAMEBUFFER, this._source?.framebuffer ?? null);
    if (this._source) gl.viewport(0, 0, this._source.width, this._source.height);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
  }

  endFrame(nowMs, rows) {
    this._hasFrame = true;
    this._settleUntil = nowMs + this._options.persistence * 6;
    return this.render(nowMs, rows);
  }

  render(nowMs, rows) {
    if (this._disposed || !this._hasFrame || !this._source || !this._emitted || this._gl.isContextLost()) {
      return false;
    }
    const submittedAt = performance.now();
    const gl = this._gl;
    gl.disable(gl.BLEND);
    gl.bindVertexArray(this._vao);
    const dt = this._lastTime ? Math.max(0, nowMs - this._lastTime) : 1000;
    const decay =
      this._options.persistence > 0 && nowMs < this._settleUntil
        ? Math.exp(-dt / this._options.persistence)
        : 0;
    this._lastTime = nowMs;
    const previous = this._history[this._historyIndex];
    this._historyIndex = 1 - this._historyIndex;
    const current = this._history[this._historyIndex];

    this._use(this._emission, current);
    this._texture(this._emission, "source", this._source, 0);
    this._texture(this._emission, "history", previous, 1);
    gl.uniform1f(this._uniform(this._emission, "phosphorPitch"), this._options.phosphorPitch);
    gl.uniform1f(this._uniform(this._emission, "decay"), decay);
    gl.uniform1f(this._uniform(this._emission, "rows"), rows);
    gl.uniform1i(this._uniform(this._emission, "regionCount"), this._regions.length);
    for (let i = 0; i < this._regions.length; i++) {
      const r = this._regions[i];
      gl.uniform4f(this._uniform(this._emission, `regionBounds[${i}]`), r.startRow, r.endRow, r.intensity, 0);
      gl.uniform3f(this._uniform(this._emission, `regionColor[${i}]`), ...r.color);
    }
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    const o = this._options;
    this._use(this._phosphors, this._emitted);
    this._texture(this._phosphors, "source", current, 0);
    gl.uniform1f(this._uniform(this._phosphors, "phosphorPitch"), o.phosphorPitch);
    gl.uniform1f(this._uniform(this._phosphors, "mask"), o.mask);
    gl.uniform1f(this._uniform(this._phosphors, "scanlines"), o.scanlines);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    let input = this._emitted;
    for (const target of this._bloom) {
      this._use(this._downsample, target);
      this._texture(this._downsample, "source", input, 0);
      gl.uniform2f(this._uniform(this._downsample, "texel"), 1 / input.width, 1 / input.height);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
      input = target;
    }

    this._use(this._composite);
    this._texture(this._composite, "source", this._emitted, 0);
    this._texture(this._composite, "nearBloom", this._bloom[0], 1);
    this._texture(this._composite, "farBloom", this._bloom[1], 2);
    gl.uniform4f(this._uniform(this._composite, "controls"), o.bloom, o.scanlines, o.mask, o.vignette);
    gl.uniform1f(this._uniform(this._composite, "exposure"), o.exposure);
    gl.uniform1f(this._uniform(this._composite, "curvature"), o.curvature);
    gl.uniform1f(this._uniform(this._composite, "aspect"), this._source.width / this._source.height);
    gl.uniform1i(this._uniform(this._composite, "spherical"), o.geometry === "sphere" ? 1 : 0);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    gl.bindVertexArray(null);
    this._frameCount++;
    this._lastFrameMs = performance.now() - submittedAt;
    this._meanFrameMs += (this._lastFrameMs - this._meanFrameMs) / this._frameCount;
    return nowMs < this._settleUntil && o.persistence > 0;
  }

  _use(pass, target) {
    const gl = this._gl;
    gl.useProgram(pass.program);
    gl.bindFramebuffer(gl.FRAMEBUFFER, target?.framebuffer ?? null);
    gl.viewport(0, 0, target?.width ?? gl.drawingBufferWidth, target?.height ?? gl.drawingBufferHeight);
  }

  _texture(pass, name, target, unit) {
    const gl = this._gl;
    gl.activeTexture(gl.TEXTURE0 + unit);
    gl.bindTexture(gl.TEXTURE_2D, target.texture);
    gl.uniform1i(this._uniform(pass, name), unit);
  }

  _uniform(pass, name) {
    if (!pass.uniforms.has(name)) pass.uniforms.set(name, this._gl.getUniformLocation(pass.program, name));
    return pass.uniforms.get(name);
  }

  _program(fragment, vertex = VERTEX) {
    const gl = this._gl;
    const program = gl.createProgram();
    if (!program) throw new Error("CRT program allocation failed");
    const shaders = [];
    try {
      for (const [type, code] of [
        [gl.VERTEX_SHADER, vertex],
        [gl.FRAGMENT_SHADER, fragment],
      ]) {
        const shader = gl.createShader(type);
        if (!shader) throw new Error("CRT shader allocation failed");
        shaders.push(shader);
        gl.shaderSource(shader, code);
        gl.compileShader(shader);
        if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
          throw new Error(`CRT shader: ${gl.getShaderInfoLog(shader)}`);
        }
        gl.attachShader(program, shader);
      }
      gl.linkProgram(program);
      if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
        throw new Error(`CRT link: ${gl.getProgramInfoLog(program)}`);
      }
      return { program, uniforms: new Map() };
    } catch (error) {
      gl.deleteProgram(program);
      throw error;
    } finally {
      for (const shader of shaders) gl.deleteShader(shader);
    }
  }

  _target(width, height, emission = false) {
    const gl = this._gl;
    const texture = gl.createTexture();
    const framebuffer = gl.createFramebuffer();
    if (!texture || !framebuffer) {
      gl.deleteTexture(texture);
      gl.deleteFramebuffer(framebuffer);
      throw new Error("CRT framebuffer allocation failed");
    }
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    let bytesPerPixel = emission && this._floatColorBuffer ? 8 : 4;
    gl.texImage2D(
      gl.TEXTURE_2D,
      0,
      bytesPerPixel === 8 ? gl.RGBA16F : gl.RGBA8,
      width,
      height,
      0,
      gl.RGBA,
      bytesPerPixel === 8 ? gl.HALF_FLOAT : gl.UNSIGNED_BYTE,
      null,
    );
    gl.bindFramebuffer(gl.FRAMEBUFFER, framebuffer);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, texture, 0);
    if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE && bytesPerPixel === 8) {
      bytesPerPixel = 4;
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, width, height, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
    }
    if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE) {
      gl.deleteTexture(texture);
      gl.deleteFramebuffer(framebuffer);
      throw new Error("CRT framebuffer incomplete");
    }
    return { texture, framebuffer, width, height, bytesPerPixel };
  }

  _deleteTargets() {
    for (const target of [
      ...(this._source ? [this._source] : []),
      ...(this._emitted ? [this._emitted] : []),
      ...this._history,
      ...this._bloom,
    ]) {
      this._gl.deleteTexture(target.texture);
      this._gl.deleteFramebuffer(target.framebuffer);
    }
    this._source = undefined;
    this._emitted = undefined;
    this._history = [];
    this._bloom = [];
  }

  dispose() {
    if (this._disposed) return;
    this._disposed = true;
    this._deleteTargets();
    this._gl.deleteVertexArray(this._vao);
    this._gl.deleteTexture(this._sceneTexture ?? null);
    this._sceneSource = undefined;
    for (const pass of [this._scene, this._emission, this._phosphors, this._downsample, this._composite]) {
      this._gl.deleteProgram(pass.program);
    }
  }
}
