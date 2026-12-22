//! The 360 panorama as one file to share: a self-contained web page that wraps the picture all around you, to look about by
//! dragging, by moving a phone, or in a headset. No account and no server — the picture is inside the page, so it's one file
//! you can send, open offline, or drop on a VR headset's browser.

use anyhow::Result;
use image::RgbImage;
use std::io::Cursor;
use std::path::Path;

/// A standalone HTML page that shows the panorama, with the picture embedded as a JPEG so the whole thing is a single file.
pub fn page(img: &RgbImage) -> Result<String> {
    let mut jpg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut Cursor::new(&mut jpg), 90).encode_image(img)?;
    Ok(VIEWER.replace("IMAGE_DATA", &format!("data:image/jpeg;base64,{}", base64(&jpg))))
}

/// Writes the page, atomically, where asked.
pub fn save(img: &RgbImage, to: &Path) -> Result<()> {
    crate::safe::write(to, page(img)?.as_bytes())
}

/// Standard base64, no line breaks: for a data URL.
pub(crate) fn base64(bytes: &[u8]) -> String {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            out.push(if i <= c.len() { SET[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

const VIEWER: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no">
<title>360 panorama</title>
<style>
  html,body{margin:0;height:100%;overflow:hidden;background:#111;font:14px/1.4 system-ui,sans-serif;color:#fff;touch-action:none}
  canvas{display:block;width:100%;height:100%}
  .bar{position:fixed;left:50%;bottom:18px;transform:translateX(-50%);display:flex;gap:8px}
  button{appearance:none;border:0;border-radius:999px;padding:10px 16px;background:rgba(20,20,22,.72);color:#fff;font:inherit;font-weight:600;cursor:pointer;backdrop-filter:blur(8px)}
  button:hover{background:rgba(40,40,44,.82)}
  button[hidden]{display:none}
  .hint{position:fixed;left:50%;top:16px;transform:translateX(-50%);padding:7px 14px;background:rgba(20,20,22,.6);border-radius:999px;opacity:.9;pointer-events:none;transition:opacity .6s}
</style>
</head>
<body>
<canvas id="c"></canvas>
<div class="hint" id="hint">Drag to look around</div>
<div class="bar">
  <button id="vr" hidden>Enter VR</button>
  <button id="gyro" hidden>Move your phone</button>
</div>
<script>
const SRC = "IMAGE_DATA";
const cv = document.getElementById("c");
const gl = cv.getContext("webgl", {antialias:true, xrCompatible:true}) || cv.getContext("experimental-webgl");
let yaw = 0, pitch = 0, fov = 75 * Math.PI/180;

// ---- a sphere, seen from the inside
function sphere(seg){
  const pos = [], idx = [];
  for (let y=0; y<=seg; y++) for (let x=0; x<=seg*2; x++){
    const u = x/(seg*2), v = y/seg, t = v*Math.PI, p = u*2*Math.PI;
    pos.push(Math.sin(t)*Math.sin(p), Math.cos(t), Math.sin(t)*Math.cos(p));
  }
  const w = seg*2+1;
  for (let y=0; y<seg; y++) for (let x=0; x<seg*2; x++){
    const a=y*w+x, b=a+w;
    idx.push(a,b,a+1, a+1,b,b+1);
  }
  return {pos:new Float32Array(pos), idx:new Uint16Array(idx)};
}
const S = sphere(48);

const prog = gl.createProgram();
function shader(type, src){ const s=gl.createShader(type); gl.shaderSource(s,src); gl.compileShader(s); gl.attachShader(prog,s); }
shader(gl.VERTEX_SHADER, `
  attribute vec3 p; uniform mat4 mvp; varying vec3 d;
  void main(){ d = p; gl_Position = mvp * vec4(p, 1.0); }`);
shader(gl.FRAGMENT_SHADER, `
  precision highp float; varying vec3 d; uniform sampler2D tex;
  const float PI = 3.14159265359;
  void main(){
    vec3 n = normalize(d);
    // (the picture's left side is the right of where the camera looks, so east, on the right of the view, is on the left of it)
    float u = 0.5 - atan(n.x, -n.z) / (2.0*PI);
    float v = 0.5 - asin(clamp(n.y, -1.0, 1.0)) / PI;
    gl_FragColor = texture2D(tex, vec2(u, v));
  }`);
gl.linkProgram(prog); gl.useProgram(prog);
const loc = gl.getAttribLocation(prog, "p");
const uMvp = gl.getUniformLocation(prog, "mvp");
const vb = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, vb); gl.bufferData(gl.ARRAY_BUFFER, S.pos, gl.STATIC_DRAW);
gl.enableVertexAttribArray(loc); gl.vertexAttribPointer(loc, 3, gl.FLOAT, false, 0, 0);
const ib = gl.createBuffer(); gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ib); gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, S.idx, gl.STATIC_DRAW);

const tex = gl.createTexture();
gl.bindTexture(gl.TEXTURE_2D, tex);
gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array([40,40,44,255]));
gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.REPEAT);
gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
const img = new Image(); img.onload = () => {
  gl.bindTexture(gl.TEXTURE_2D, tex);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, img);
}; img.src = SRC;

// ---- small matrix helpers (column-major)
function mul(a,b){ const o=new Float32Array(16); for(let i=0;i<4;i++)for(let j=0;j<4;j++){let s=0;for(let k=0;k<4;k++)s+=a[k*4+j]*b[i*4+k];o[i*4+j]=s;} return o; }
function perspective(f, aspect){ const t=1/Math.tan(f/2), n=.1, fa=100; return new Float32Array([t/aspect,0,0,0, 0,t,0,0, 0,0,(fa+n)/(n-fa),-1, 0,0,2*fa*n/(n-fa),0]); }
function rotX(a){ const c=Math.cos(a),s=Math.sin(a); return new Float32Array([1,0,0,0, 0,c,s,0, 0,-s,c,0, 0,0,0,1]); }
function rotY(a){ const c=Math.cos(a),s=Math.sin(a); return new Float32Array([c,0,-s,0, 0,1,0,0, s,0,c,0, 0,0,0,1]); }

function resize(){ const d=devicePixelRatio||1; cv.width=innerWidth*d; cv.height=innerHeight*d; }
addEventListener("resize", resize); resize();

function drawFlat(){
  resize();
  gl.viewport(0,0,cv.width,cv.height);
  const mvp = mul(perspective(fov, cv.width/cv.height), mul(rotX(pitch), rotY(yaw)));
  gl.uniformMatrix4fv(uMvp, false, mvp);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.drawElements(gl.TRIANGLES, S.idx.length, gl.UNSIGNED_SHORT, 0);
}
let xr = null;
function loop(){ if(!xr){ drawFlat(); requestAnimationFrame(loop); } }
loop();

// ---- drag and touch to look
let drag=null;
function down(x,y){ drag=[x,y]; }
function move(x,y){ if(!drag) return; yaw -= (x-drag[0])*0.005; pitch += (y-drag[1])*0.005; pitch=Math.max(-1.5,Math.min(1.5,pitch)); drag=[x,y]; fade(); }
function up(){ drag=null; }
cv.addEventListener("mousedown", e=>down(e.clientX,e.clientY));
addEventListener("mousemove", e=>move(e.clientX,e.clientY));
addEventListener("mouseup", up);
cv.addEventListener("touchstart", e=>{ if(e.touches.length===1) down(e.touches[0].clientX,e.touches[0].clientY); pinch=e.touches.length===2?gap(e):null; }, {passive:true});
cv.addEventListener("touchmove", e=>{ if(e.touches.length===1&&!pinch) move(e.touches[0].clientX,e.touches[0].clientY); else if(e.touches.length===2&&pinch){ const g=gap(e); fov=Math.max(0.4,Math.min(1.9, fov*pinch/g)); pinch=g; } e.preventDefault(); }, {passive:false});
cv.addEventListener("touchend", up);
let pinch=null; function gap(e){ const a=e.touches[0],b=e.touches[1]; return Math.hypot(a.clientX-b.clientX,a.clientY-b.clientY); }
addEventListener("wheel", e=>{ fov=Math.max(0.4,Math.min(1.9, fov+e.deltaY*0.001)); }, {passive:true});
const hint=document.getElementById("hint"); let seen=false;
function fade(){ if(!seen){ seen=true; hint.style.opacity=0; } }

// ---- a phone's own movement
const gyroBtn=document.getElementById("gyro");
if (window.DeviceOrientationEvent && /Mobi|Android|iPhone|iPad/i.test(navigator.userAgent)) gyroBtn.hidden=false;
gyroBtn.onclick=async()=>{
  try{ if(DeviceOrientationEvent.requestPermission){ if(await DeviceOrientationEvent.requestPermission()!=="granted") return; } }catch(e){}
  gyroBtn.hidden=true; fade();
  addEventListener("deviceorientation", e=>{
    if(e.alpha==null) return;
    const z=e.alpha*Math.PI/180, x=e.beta*Math.PI/180, y=e.gamma*Math.PI/180;
    const o=(screen.orientation&&screen.orientation.angle||0)*Math.PI/180;
    yaw = -z - o; pitch = Math.max(-1.5, Math.min(1.5, x - Math.PI/2));
  });
};

// ---- a headset, through WebXR
const vrBtn=document.getElementById("vr");
if (navigator.xr) navigator.xr.isSessionSupported("immersive-vr").then(ok=>{ vrBtn.hidden=!ok; });
vrBtn.onclick=async()=>{
  const session = await navigator.xr.requestSession("immersive-vr");
  xr = session;
  await gl.makeXRCompatible();
  const layer = new XRWebGLLayer(session, gl);
  session.updateRenderState({baseLayer: layer});
  const space = await session.requestReferenceSpace("local");
  session.addEventListener("end", ()=>{ xr=null; loop(); });
  session.requestAnimationFrame(function onXR(t, frame){
    const pose = frame.getViewerPose(space);
    const gllayer = session.renderState.baseLayer;
    gl.bindFramebuffer(gl.FRAMEBUFFER, gllayer.framebuffer);
    gl.clear(gl.COLOR_BUFFER_BIT);
    if (pose) for (const view of pose.views){
      const vp = gllayer.getViewport(view);
      gl.viewport(vp.x, vp.y, vp.width, vp.height);
      // the panorama sits at infinity: keep the rotation, drop the eye's place, so both eyes see the same world
      const v = view.transform.inverse.matrix.slice(); v[12]=v[13]=v[14]=0;
      gl.uniformMatrix4fv(uMvp, false, mul(view.projectionMatrix, v));
      gl.drawElements(gl.TRIANGLES, S.idx.length, gl.UNSIGNED_SHORT, 0);
    }
    session.requestAnimationFrame(onXR);
  });
};
</script>
</body>
</html>
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_is_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xff, 0xff]), "////");
    }

    #[test]
    fn the_page_is_one_self_contained_file() {
        let img = RgbImage::from_pixel(8, 4, image::Rgb([120, 90, 60]));
        let html = page(&img).unwrap();
        // the picture is embedded, so there's nothing to fetch
        assert!(html.contains("data:image/jpeg;base64,"));
        assert!(!html.contains("IMAGE_DATA"));
        assert!(!html.contains("http://") && !html.contains("https://") && !html.contains("src=\"http"));
        // and it really is a web page
        assert!(html.starts_with("<!DOCTYPE html>") && html.contains("immersive-vr"));
        // the picture is drawn with its left side to the right of where the camera looks, so it is read the other way round
        assert!(html.contains("0.5 - atan(n.x, -n.z)"));
    }
}
