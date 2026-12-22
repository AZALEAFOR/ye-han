// The living illustration: one full-window WebGL quad that layers the painted plate by depth. Two
// plates with one map each: the manor at night, and for the light theme the cathedral by day.
//
//   ink ── plate (parallax by depth, ribbon sways) ── lit windows flicker ── drifting mist
//   behind the bird and the gate ── thin front mist ── melt into ink on the left ── grain
//
// Budget: 30 fps, only while the window is visible, focused and motion is allowed. Otherwise a
// single still frame stays on screen. Any failure returns null and Art.tsx shows the still image.

export interface SceneFrame {
  /** Device-pixel ratio actually used. */
  dpr: number;
  /** Left edge of the painting box and the melt zone, CSS px. */
  artLeft: number;
  meltFrom: number;
  meltTo: number;
  /** CSS px per design unit (root font size / 16). */
  unit: number;
}

export interface Scene {
  resize(width: number, height: number, frame: SceneFrame): void;
  setPointer(x: number, y: number): void;
  setRunning(on: boolean): void;
  dispose(): void;
}

const VERT = "attribute vec2 a;void main(){gl_Position=vec4(a,0.,1.);}";

const FRAG = `
precision highp float;
uniform sampler2D uPlate, uMap;
uniform vec2 uRes;
uniform vec4 uBox;      // painting rect: x, y, w, h (device px, y down)
uniform vec2 uMelt;     // device px
uniform vec2 uPar;      // -1..1
uniform float uTime, uUnit, uIn, uDay;

float hash(vec2 p){ p=fract(p*vec2(123.34,456.21)); p+=dot(p,p+45.32); return fract(p.x*p.y); }
float noise(vec2 p){
  vec2 i=floor(p), f=fract(p); f=f*f*(3.-2.*f);
  return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),mix(hash(i+vec2(0,1)),hash(i+vec2(1,1)),f.x),f.y);
}
float fbm(vec2 p){
  float v=0., a=.5;
  for(int i=0;i<4;i++){ v+=a*noise(p); p=p*2.03+vec2(17.1,9.2); a*=.5; }
  return v;
}

// The seal's ribbon: fades in over the first two, out over the last two.
float within(float v, vec4 e){ return smoothstep(e.x,e.y,v)*(1.-smoothstep(e.z,e.w,v)); }

void main(){
  vec2 px = vec2(gl_FragCoord.x, uRes.y-gl_FragCoord.y);
  vec2 scr = px/uRes;
  vec3 ink = vec3(.0510,.1176,.1294);
  // Ink field: a breath of light from the upper left, deeper towards the foot.
  vec3 left = ink*(1.05-.16*scr.y) + vec3(.004,.008,.009)*(1.-scr.x);
  left = mix(left,vec3(.9804,.9804,.9725),uDay);   // --ink of the light theme

  vec3 col = left;
  float melt = clamp((px.x-uMelt.x)/(uMelt.y-uMelt.x),0.,1.);
  if(px.x > uMelt.x){
    vec2 uv = (px-uBox.xy)/uBox.zw;
    vec2 st = (uv-.5)*.982+.5;                      // overscan for parallax
    vec2 amp = uPar*vec2(9.,6.)*uUnit/uBox.zw;
    float d = texture2D(uMap,st).r;
    vec2 q = st-amp*(d-.38);
    d = mix(d,texture2D(uMap,q).r,.65);
    q = st-amp*(d-.38);

    // The seal's ribbon hangs in a light wind: more sway towards its tip.
    float rib = uDay > .5 ? within(q.y,vec4(.285,.400,.412,.440))*within(q.x,vec4(.640,.655,.690,.705))
                          : within(q.y,vec4(.325,.470,.478,.530))*within(q.x,vec4(.505,.535,.585,.620));
    q.x += rib*.0042*sin(uTime*1.15-q.y*16.);

    vec3 p = texture2D(uPlate,q).rgb;
    vec3 m = texture2D(uMap,q).rgb;

    if(uDay > .5){
      // Stained glass catches the sun as thin cloud passes.
      float sun = noise(vec2(uTime*.23,q.x*7.));
      p += (p-.25)*vec3(.62,.50,.34)*m.g*(sun-.35)*.8;
      float sd = distance((q-vec2(.706,.142))*vec2(1.5,1.),vec2(0.));
      p += vec3(1.,.93,.80)*smoothstep(.52,.10,sd)*(.012+.016*sin(uTime*.31));

      vec2 w = vec2(uv.x*3.4,uv.y*4.6);
      float mist = smoothstep(.36,.84,fbm(w+vec2(uTime*.021,uTime*.004))*.62+fbm(w*1.7+vec2(-uTime*.033,3.7))*.5)*m.b;
      p = mix(p,vec3(.955,.968,.982),mist*.62);
      float veil = smoothstep(.78,1.06,uv.y)*smoothstep(.34,.80,fbm(w*.8+vec2(uTime*.045,8.)));
      p = mix(p,vec3(.972,.977,.982),veil*.42);
      // Quiet the corner behind the window controls.
      p = mix(p,vec3(.980,.982,.980),.42*smoothstep(.11,0.,scr.y));
    } else {
      // Lit windows breathe independently.
      float cell = floor(q.x*13.)+floor(q.y*7.)*17.;
      float fl = noise(vec2(uTime*1.7+cell*7.3,cell))*.65+noise(vec2(uTime*5.1,cell*3.1))*.35;
      p += p*vec3(1.05,.72,.34)*m.g*(fl-.5)*.85;

      // Moon halo, barely alive.
      float md = distance((q-vec2(.592,.212))*vec2(1.155,1.),vec2(0.));
      p += vec3(.86,.87,.80)*smoothstep(.62,.18,md)*(.018+.014*sin(uTime*.31));

      // Mist between the house and the gate, two drifting sheets.
      vec2 w = vec2(uv.x*2.6,uv.y*4.6);
      float a1 = fbm(w+vec2(uTime*.021,uTime*.004));
      float a2 = fbm(w*1.7+vec2(-uTime*.033,3.7));
      float mist = smoothstep(.36,.84,a1*.62+a2*.5)*m.b;
      p = mix(p,vec3(.445,.545,.575),mist*.46);
      // A thin veil in front of everything near the ground.
      float veil = smoothstep(.74,1.04,uv.y)*smoothstep(.34,.80,fbm(w*.8+vec2(uTime*.045,8.)));
      p = mix(p,vec3(.36,.46,.49),veil*.30);

      // Quiet the corner behind the window controls and the outer rim.
      p *= 1.-.26*smoothstep(.10,0.,scr.y);
      p *= 1.-.30*smoothstep(.62,1.12,distance(scr,vec2(.70,.46))*1.25);
    }

    // Melt into ink with a misty, uneven edge.
    float edge = (fbm(vec2(scr.x*5.,scr.y*3.4)+vec2(uTime*.012,2.))-.47)*.42;
    float k = smoothstep(0.,1.,clamp(melt+edge*melt*(1.-melt)*4.*.6,0.,1.));
    col = mix(left,p,k*uIn);
  }
  // Static paper grain; also removes banding in the dark field.
  float g = hash(floor(px)+.37)-.5;
  float tooth = noise(px/(1.6*uUnit))-.5;
  col += (g*.011+tooth*.008)*(1.-.5*uDay);
  gl_FragColor = vec4(col,1.);
}`;

function compile(gl: WebGLRenderingContext, type: number, src: string): WebGLShader {
  const sh = gl.createShader(type)!;
  gl.shaderSource(sh, src);
  gl.compileShader(sh);
  if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(sh) ?? "shader");
  return sh;
}

function loadImage(src: string): Promise<HTMLImageElement> {
  const im = new Image();
  im.decoding = "async";
  im.src = src;
  return im.decode().then(() => im);
}

const FRAME_MS = 1000 / 30;
const INTRO_S = 0.55;

export async function createScene(canvas: HTMLCanvasElement, plateUrl: string, mapUrl: string, day: boolean, allowSoftware: boolean, cancelled: () => boolean, onLost: () => void): Promise<Scene | null> {
  const gl = canvas.getContext("webgl", {
    alpha: false,
    antialias: false,
    depth: false,
    stencil: false,
    powerPreference: "low-power",
    failIfMajorPerformanceCaveat: !allowSoftware,
    preserveDrawingBuffer: false,
  });
  if (!gl) return null;

  const [plate, map] = await Promise.all([loadImage(plateUrl), loadImage(mapUrl)]);
  // Everything below runs in one go, so two effects sharing a canvas cannot interleave GL state.
  if (cancelled()) return null;
  const prog = gl.createProgram()!;
  gl.attachShader(prog, compile(gl, gl.VERTEX_SHADER, VERT));
  gl.attachShader(prog, compile(gl, gl.FRAGMENT_SHADER, FRAG));
  gl.linkProgram(prog);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(prog) ?? "link");
  gl.useProgram(prog);

  const buf = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buf);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.bindAttribLocation(prog, 0, "a");
  gl.vertexAttribPointer(gl.getAttribLocation(prog, "a"), 2, gl.FLOAT, false, 0, 0);

  const textures = [plate, map].map((im, i) => {
    const t = gl.createTexture();
    gl.activeTexture(gl.TEXTURE0 + i);
    gl.bindTexture(gl.TEXTURE_2D, t);
    gl.pixelStorei(gl.UNPACK_COLORSPACE_CONVERSION_WEBGL, gl.NONE);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB, gl.RGB, gl.UNSIGNED_BYTE, im);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    return t;
  });
  const loc = (n: string) => gl.getUniformLocation(prog, n);
  const u = { res: loc("uRes"), box: loc("uBox"), melt: loc("uMelt"), par: loc("uPar"), time: loc("uTime"), unit: loc("uUnit"), intro: loc("uIn") };
  gl.uniform1i(loc("uPlate"), 0);
  gl.uniform1i(loc("uMap"), 1);
  gl.uniform1f(loc("uDay"), day ? 1 : 0);

  const aspect = plate.naturalWidth / plate.naturalHeight;
  // Start from a settled moment so the first still frame already has shaped mist.
  let clock = 40;
  let shown = 0;
  let last = 0;
  let raf = 0;
  let running = false;
  let disposed = false;
  const target = { x: 0, y: 0 };
  const eased = { x: 0, y: 0 };

  const draw = () => {
    if (disposed || gl.isContextLost()) return;
    gl.uniform1f(u.time, clock);
    gl.uniform2f(u.par, eased.x, eased.y);
    gl.uniform1f(u.intro, Math.min(1, shown / INTRO_S));
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  };

  const tick = (now: number) => {
    raf = requestAnimationFrame(tick);
    if (now - last < FRAME_MS - 2) return;
    const dt = Math.min(0.1, (now - last) / 1000);
    last = now;
    clock += dt;
    shown += dt;
    const k = 1 - Math.exp(-dt * 3.2);
    eased.x += (target.x - eased.x) * k;
    eased.y += (target.y - eased.y) * k;
    draw();
  };

  canvas.addEventListener("webglcontextlost", (e) => {
    e.preventDefault();
    cancelAnimationFrame(raf);
    if (!disposed) onLost();
  });

  return {
    resize(width, height, f) {
      const w = Math.max(1, Math.round(width * f.dpr));
      const h = Math.max(1, Math.round(height * f.dpr));
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
      }
      gl.viewport(0, 0, w, h);
      // Cover the box, anchored to its right edge; trim more from the foot than from the moon.
      const bx = f.artLeft * f.dpr;
      const bw = w - bx;
      const pw = Math.max(bw, h * aspect);
      const ph = pw / aspect;
      gl.uniform2f(u.res, w, h);
      gl.uniform4f(u.box, w - pw, (h - ph) * 0.38, pw, ph);
      gl.uniform2f(u.melt, f.meltFrom * f.dpr, f.meltTo * f.dpr);
      gl.uniform1f(u.unit, f.unit * f.dpr);
      draw();
    },
    setPointer(x, y) {
      target.x = x;
      target.y = y;
    },
    setRunning(on) {
      // Not started yet and staying still (reduced motion, no focus): the painting is due all the same.
      if (disposed || (on === running && (on || shown >= INTRO_S))) return;
      running = on;
      cancelAnimationFrame(raf);
      if (on) {
        last = performance.now();
        raf = requestAnimationFrame(tick);
      } else {
        shown = INTRO_S;
        draw();
      }
    },
    dispose() {
      disposed = true;
      cancelAnimationFrame(raf);
      textures.forEach((t) => gl.deleteTexture(t));
      gl.deleteBuffer(buf);
      gl.deleteProgram(prog);
    },
  };
}
