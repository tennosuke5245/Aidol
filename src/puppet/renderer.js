// 人偶的 WebGL2 畫面：每個部件一張貼圖、一段索引；頂點位置每幀從引擎拿。
// - 貼圖用預乘 alpha（createImageBitmap premultiply），混色 ONE / ONE_MINUS_SRC_ALPHA，邊緣不會有黑邊。
// - 白目寫入 stencil（一半以上不透明的地方才寫），瞳只畫在同一隻眼的白目裡面：眨眼、看旁邊都不會跑出眼眶。
// - 位置是原圖像素（例如 1024×1024），u_view 把它換成畫布像素（scale, offsetX, offsetY），u_size 是畫布大小。
// - u_cut > 0 時，透明到這個值以下的像素丟掉（寫 stencil 的白目用，淡淡的邊緣不算眼眶）。
// - 畫布大小跟著 CSS 大小與裝置像素比（resize）。

const VERT = `#version 300 es
in vec2 a_pos;
in vec2 a_uv;
uniform vec4 u_view;
uniform vec2 u_size;
out vec2 v_uv;
void main() {
  vec2 p = a_pos * u_view.x + u_view.yz;
  gl_Position = vec4(p.x / u_size.x * 2.0 - 1.0, 1.0 - p.y / u_size.y * 2.0, 0.0, 1.0);
  v_uv = a_uv;
}`;

const FRAG = `#version 300 es
precision mediump float;
in vec2 v_uv;
uniform sampler2D u_tex;
uniform float u_cut;
out vec4 color;
void main() {
  vec4 c = texture(u_tex, v_uv);
  if (c.a < u_cut) discard;
  color = c;
}`;

function compile(gl, type, source) {
  const shader = gl.createShader(type);
  gl.shaderSource(shader, source);
  gl.compileShader(shader);
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(shader) || 'shader compile failed');
  return shader;
}

export async function loadPartImages(parts, urlOf) {
  return Promise.all(parts.map(async (part) => {
    const blob = await (await fetch(urlOf(part.file))).blob();
    return createImageBitmap(blob, { premultiplyAlpha: 'premultiply', colorSpaceConversion: 'none' });
  }));
}

// headroom 是預覽在原畫上方留給動作的空間，與繪製、點擊共用原畫座標。
export function fitPuppetView({ w, h }, width, height, headroom = 0) {
  const scale = Math.min(width / w, height / (h + headroom));
  return [scale, (width - w * scale) / 2, (height - (h + headroom) * scale) / 2 + headroom * scale];
}

export function createRenderer(canvas, puppet, images, headroom = 0) {
  // 投影遮罩只佔一個 stencil bit，和眼睛的遮罩可同時使用。
  const shadowReceivers = puppet.parts.map(part => {
    if (!part.shadowOn) return -1;
    const source = puppet.parts.findIndex(p => p.id === part.shadowOn);
    if (source < 0 || part.id === part.shadowOn) throw new Error(`invalid shadow receiver for ${part.id}`);
    return source;
  });
  const gl = canvas.getContext('webgl2', { premultipliedAlpha: true, alpha: true, antialias: true, stencil: true });
  if (!gl) throw Object.assign(new Error('WebGL2 is not available'), { code: 'NO_WEBGL2' });
  const program = gl.createProgram();
  gl.attachShader(program, compile(gl, gl.VERTEX_SHADER, VERT));
  gl.attachShader(program, compile(gl, gl.FRAGMENT_SHADER, FRAG));
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program) || 'program link failed');
  const loc = { pos: gl.getAttribLocation(program, 'a_pos'), uv: gl.getAttribLocation(program, 'a_uv'), view: gl.getUniformLocation(program, 'u_view'), size: gl.getUniformLocation(program, 'u_size'), tex: gl.getUniformLocation(program, 'u_tex'), cut: gl.getUniformLocation(program, 'u_cut') };

  const vao = gl.createVertexArray();
  gl.bindVertexArray(vao);
  const posBuffer = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, posBuffer);
  gl.bufferData(gl.ARRAY_BUFFER, puppet.vertexCount * 8, gl.DYNAMIC_DRAW);
  gl.enableVertexAttribArray(loc.pos);
  gl.vertexAttribPointer(loc.pos, 2, gl.FLOAT, false, 0, 0);
  const uvBuffer = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, uvBuffer);
  gl.bufferData(gl.ARRAY_BUFFER, puppet.uvs(), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(loc.uv);
  gl.vertexAttribPointer(loc.uv, 2, gl.FLOAT, false, 0, 0);
  const indexBuffer = gl.createBuffer();
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, indexBuffer);
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, puppet.indices(), gl.STATIC_DRAW);
  gl.bindVertexArray(null);

  const textures = images.map((image) => {
    const tex = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, image);
    gl.generateMipmap(gl.TEXTURE_2D);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    return tex;
  });

  const drawPart = i => {
    const part = puppet.parts[i];
    gl.bindTexture(gl.TEXTURE_2D, textures[i]);
    gl.drawElements(gl.TRIANGLES, part.indexCount, gl.UNSIGNED_INT, part.firstIndex * 4);
  };

  return {
    gl,
    resize() {
      const ratio = Math.min(2, globalThis.devicePixelRatio || 1);
      const width = Math.max(1, Math.round(canvas.clientWidth * ratio));
      const height = Math.max(1, Math.round(canvas.clientHeight * ratio));
      if (canvas.width !== width || canvas.height !== height) { canvas.width = width; canvas.height = height; }
    },
    draw() {
      const { width, height } = canvas;
      gl.viewport(0, 0, width, height);
      gl.clearColor(0, 0, 0, 0);
      gl.clearStencil(0);
      gl.clear(gl.COLOR_BUFFER_BIT | gl.STENCIL_BUFFER_BIT);
      gl.useProgram(program);
      gl.bindVertexArray(vao);
      gl.bindBuffer(gl.ARRAY_BUFFER, posBuffer);
      gl.bufferSubData(gl.ARRAY_BUFFER, 0, puppet.positions());
      const [scale, ox, oy] = fitPuppetView(puppet.rig.canvas, width, height, headroom);
      gl.uniform4f(loc.view, scale, ox, oy, 0);
      gl.uniform2f(loc.size, width, height);
      gl.uniform1i(loc.tex, 0);
      gl.activeTexture(gl.TEXTURE0);
      gl.enable(gl.BLEND);
      gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
      gl.enable(gl.STENCIL_TEST);
      puppet.parts.forEach((part, i) => {
        const ref = (part.side ?? -1) + 1;
        if (shadowReceivers[i] !== -1) {
          const shadowBit = 4;
          gl.stencilMask(shadowBit);
          gl.clear(gl.STENCIL_BUFFER_BIT);
          gl.stencilFunc(gl.ALWAYS, shadowBit, shadowBit);
          gl.stencilOp(gl.KEEP, gl.KEEP, gl.REPLACE);
          gl.colorMask(false, false, false, false);
          gl.uniform1f(loc.cut, 0.5);
          drawPart(shadowReceivers[i]);
          gl.colorMask(true, true, true, true);
          gl.stencilMask(0xff);
          gl.stencilFunc(gl.EQUAL, shadowBit, shadowBit);
          gl.stencilOp(gl.KEEP, gl.KEEP, gl.KEEP);
          gl.uniform1f(loc.cut, 0);
          // 貼圖記錄膚色的亮暗比例。相乘保留脖子原有的墨線與透明邊緣。
          gl.blendFuncSeparate(gl.DST_COLOR, gl.ONE_MINUS_SRC_ALPHA, gl.ZERO, gl.ONE);
          drawPart(i);
          gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
          return;
        } else if (part.role === 'eyeWhite') {
          // 白目畫兩次：先照常畫顏色（邊緣柔和），再只寫 stencil，而且只寫一半以上不透明的地方：
          // 閉眼時白目被壓扁，剩下的淡淡邊緣不會讓瞳從底下透出來
          gl.stencilFunc(gl.ALWAYS, 0, 0xff);
          gl.stencilOp(gl.KEEP, gl.KEEP, gl.KEEP);
          gl.uniform1f(loc.cut, 0);
          drawPart(i);
          gl.colorMask(false, false, false, false);
          gl.stencilFunc(gl.ALWAYS, ref, 0x03);
          gl.stencilOp(gl.KEEP, gl.KEEP, gl.REPLACE);
          gl.uniform1f(loc.cut, 0.5);
          drawPart(i);
          gl.colorMask(true, true, true, true);
          return;
        } else if (part.role === 'iris') {
          gl.stencilFunc(gl.EQUAL, ref, 0x03);
          gl.stencilOp(gl.KEEP, gl.KEEP, gl.KEEP);
          gl.uniform1f(loc.cut, 0);
        } else {
          gl.stencilFunc(gl.ALWAYS, 0, 0xff);
          gl.stencilOp(gl.KEEP, gl.KEEP, gl.KEEP);
          gl.uniform1f(loc.cut, 0);
        }
        drawPart(i);
      });
      gl.disable(gl.STENCIL_TEST);
      gl.bindVertexArray(null);
    },
    dispose() {
      textures.forEach((tex) => gl.deleteTexture(tex));
      [posBuffer, uvBuffer, indexBuffer].forEach((buffer) => gl.deleteBuffer(buffer));
      gl.deleteVertexArray(vao);
      gl.deleteProgram(program);
      images.forEach((image) => image.close?.());
    },
  };
}
