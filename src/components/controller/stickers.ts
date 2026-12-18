// Draws the stickers on the controller. The ones that lie still are combined into one picture for
// the front and one for the back, so twenty cost as much as one; the one that's being moved is
// drawn on its own, from a few numbers. The shell's shader always has both, so adding the first
// sticker never builds it again.
import * as THREE from "three";
import { wake } from "../../lib/frames";
import type { Side, Sticker } from "../../lib/looks";
import { artKey, drawArt, type Art } from "../../lib/stickerArt";
import { AREA, heightAt, makeSkin, normalAt, skinTexture, type Skin, type SkinPart } from "./skin";

const SIDES: Side[] = ["front", "back"];

function nothing(): THREE.Texture {
  const t = new THREE.DataTexture(new Uint8Array(4), 1, 1);
  t.needsUpdate = true;
  return t;
}

/** What the shell's shader reads. */
export function stickerUniforms() {
  return {
    /** The stickers that lie still, as seen from each side. */
    uFrontArt: { value: nothing() },
    uBackArt: { value: nothing() },
    /** The shell's height, front and back (see skin.ts). */
    uSkin: { value: nothing() },
    /** Whether there are any on the front, on the back. */
    uStuck: { value: new THREE.Vector2() },
    /** The one that's moved: 1 on the front, -1 on the back, 0 none; and its picture. */
    uLive: { value: 0 },
    uLiveArt: { value: nothing() },
    ...placed(),
  };
}
export type StickerUniforms = ReturnType<typeof stickerUniforms>;

/** Where a sticker is: its middle, and its directions right, up and out, scaled so that its edges
 *  are at 1. */
const placed = () => ({ uAt: { value: new THREE.Vector3() }, uRight: { value: new THREE.Vector3() }, uUp: { value: new THREE.Vector3() }, uOut: { value: new THREE.Vector3() } });

const PLACE_GLSL = /* glsl */ `
uniform vec3 uAt;
uniform vec3 uRight;
uniform vec3 uUp;
uniform vec3 uOut;
// The sticker's colour (not yet multiplied by its alpha) at a point of the shell: it's laid flat
// against the shell at its middle.
vec4 stickerAt(sampler2D art, vec3 p) {
  vec3 d = p - uAt;
  vec2 uv = vec2(dot(d, uRight), dot(d, uUp));
  vec4 c = texture2D(art, uv * 0.5 + 0.5);
  float there = step(max(abs(uv.x), abs(uv.y)), 1.0) * step(abs(dot(d, uOut)), 1.5);
  c.rgb = c.a > 0.001 ? min(c.rgb / c.a, 1.0) : vec3(0.0);
  c.rgb = mix(pow((c.rgb + 0.055) / 1.055, vec3(2.4)), c.rgb / 12.92, vec3(lessThanEqual(c.rgb, vec3(0.04045))));
  c.a *= there;
  return c;
}
`;

const n = (v: number) => v.toFixed(1);
const SKIN_UV = `(p.xz - vec2(${n(AREA.x)}, ${n(AREA.z)}) + 0.5) / vec2(${n(AREA.w)}, ${n(AREA.h)})`;

/** For the shell's own shader: `stickers(p, up, back)` is what's stuck at a point, and how much. */
export const STICKER_GLSL = /* glsl */ `
uniform sampler2D uFrontArt;
uniform sampler2D uBackArt;
uniform sampler2D uSkin;
uniform vec2 uStuck;
uniform float uLive;
uniform sampler2D uLiveArt;
${PLACE_GLSL}
vec4 stickers(vec3 p, float up, bool back) {
  vec4 c = vec4(0.0);
  bool live = back ? uLive < -0.5 : uLive > 0.5;
  bool still = (back ? uStuck.y : uStuck.x) > 0.5;
  if (!live && !still) return c;
  vec2 uv = ${SKIN_UV};
  vec2 skin = texture2D(uSkin, uv).rg;
  float y = back ? skin.g : skin.r;
  float facing = back ? -up : up;
  // Only on the shell itself, not down in the wells round the sticks.
  float on = smoothstep(0.02, 0.12, facing) * (1.0 - smoothstep(1.6, 2.4, abs(p.y - y) * max(facing, 0.2)));
  if (still) {
    c = back ? texture2D(uBackArt, uv) : texture2D(uFrontArt, uv);
    c.rgb = c.a > 0.001 ? c.rgb / c.a : vec3(0.0);
  }
  if (live) {
    vec4 l = stickerAt(uLiveArt, vec3(p.x, y, p.z));
    float a = l.a + c.a * (1.0 - l.a);
    c = vec4(a > 0.001 ? (l.rgb * l.a + c.rgb * c.a * (1.0 - l.a)) / a : vec3(0.0), a);
  }
  return vec4(c.rgb, c.a * on);
}
`;

const FLAT_UP = new THREE.Vector3(0, 0, -1);

/** A sticker's directions on the shell: right and up as it's seen from outside, and out. */
export function frameOf(skin: Skin, s: Pick<Sticker, "side" | "x" | "z" | "turn">) {
  const map = skin[s.side];
  const at = new THREE.Vector3(s.x, heightAt(map, s.x, s.z), s.z);
  const out = normalAt(map, s.side, s.x, s.z);
  // Up is away from the player, as far as the shell allows there.
  const right = new THREE.Vector3().crossVectors(FLAT_UP, out).normalize();
  right.applyAxisAngle(out, (-s.turn * Math.PI) / 180);
  return { at, out, right, up: new THREE.Vector3().crossVectors(out, right) };
}

type Placed = ReturnType<typeof placed>;
function place(u: Placed, skin: Skin, s: Sticker) {
  const f = frameOf(skin, s);
  const k = 2 / s.size;
  u.uAt.value.copy(f.at);
  u.uRight.value.copy(f.right).multiplyScalar(k);
  u.uUp.value.copy(f.up).multiplyScalar(k);
  u.uOut.value.copy(f.out).multiplyScalar(k);
}

/** Fewer pixels where memory and the graphics card are likely small. */
const sideOf = (r: THREE.WebGLRenderer) => Math.min(r.capabilities.maxTextureSize, (navigator.hardwareConcurrency || 8) <= 4 || innerWidth < 500 ? 1024 : 2048);

type Drawn = { art: Art; texture: THREE.Texture };

/** The stickers of one controller: what's wanted, and what's on the graphics card. */
export class Stickers {
  skin: Skin | null = null;
  private list: Sticker[] = [];
  private live: Sticker | null = null;
  private changed = false;
  /** The pictures drawn so far; null ones can't be read. */
  private arts = new Map<string, Drawn | null | "loading">();
  private drawing: Promise<void> = Promise.resolve();
  private sheets: Record<Side, THREE.WebGLRenderTarget | null> = { front: null, back: null };
  private on: Record<Side, string> = { front: "[]", back: "[]" };
  /** Keep the pictures: someone is about to move one. */
  private editing = false;
  private press: { scene: THREE.Scene; camera: THREE.OrthographicCamera; quad: THREE.Mesh; material: THREE.ShaderMaterial } | null = null;
  private empty = nothing();

  constructor(
    private renderer: THREE.WebGLRenderer,
    private uniforms: StickerUniforms,
    private parts: SkinPart[],
  ) {}

  /** The stickers to show, in order, and the one that's being moved. */
  want(list: Sticker[], live: Sticker | null) {
    if (list === this.list && live === this.live) return;
    this.list = list;
    this.live = live;
    this.changed = true;
  }

  edit(on: boolean) {
    this.editing = on;
    this.changed = true;
    if (on) this.ready();
  }

  /** The shell's map, made when it's first needed. */
  ready(): Skin {
    if (!this.skin) {
      this.skin = makeSkin(this.parts);
      this.uniforms.uSkin.value = skinTexture(this.skin);
    }
    return this.skin;
  }

  /** A sticker's picture once it's drawn. */
  art(s: Sticker): Art | null {
    const d = this.arts.get(artKey(s));
    return d && d !== "loading" ? d.art : null;
  }

  private draw(s: Sticker) {
    const key = artKey(s);
    if (this.arts.has(key)) return;
    this.arts.set(key, "loading");
    // One after the other, with room for a frame between them.
    this.drawing = this.drawing
      .then(() => new Promise((r) => setTimeout(r)))
      .then(() => drawArt(s))
      .catch(() => null)
      .then((art) => {
        if (!art) {
          this.arts.set(key, null);
        } else {
          const texture = new THREE.CanvasTexture(art.canvas);
          // Made ready for being seen through before it's made smaller, so no dark edges show.
          texture.premultiplyAlpha = true;
          texture.anisotropy = 4;
          this.arts.set(key, { art, texture });
        }
        this.changed = true;
        wake();
      });
  }

  /** Brings the graphics card up to date. Called before every frame; costs nothing when nothing
   *  changed. Returns whether all of it is there. */
  update(): boolean {
    if (!this.changed) return true;
    this.changed = false;
    const { list, live, uniforms: U } = this;
    if (!list.length && !live && this.on.front === "[]" && this.on.back === "[]") {
      U.uLive.value = 0;
      if (!this.editing) this.forget();
      return true;
    }
    this.ready();
    const all = live ? [...list, live] : list;
    for (const s of all) this.draw(s);
    const waiting = all.some((s) => this.arts.get(artKey(s)) === "loading");
    // Until a picture is there, what's shown stays.
    if (waiting) return false;
    for (const side of SIDES) {
      const still = list.filter((s) => s.side === side && s.id !== live?.id);
      const key = JSON.stringify(still);
      if (key === this.on[side]) continue;
      this.on[side] = key;
      this.combine(side, still);
    }
    const drawn = live && this.arts.get(artKey(live));
    U.uLive.value = 0;
    if (live && drawn && drawn !== "loading") {
      U.uLive.value = live.side === "front" ? 1 : -1;
      U.uLiveArt.value = drawn.texture;
      place(U, this.skin!, live);
    }
    if (!this.editing) this.forget();
    return true;
  }

  /** Presses these stickers into one picture of that side. */
  private combine(side: Side, stickers: Sticker[]) {
    const { renderer: r, uniforms: U } = this;
    const uniform = side === "front" ? U.uFrontArt : U.uBackArt;
    U.uStuck.value.setComponent(side === "front" ? 0 : 1, stickers.length ? 1 : 0);
    if (!stickers.length) {
      uniform.value = this.empty;
      this.sheets[side]?.dispose();
      this.sheets[side] = null;
      return;
    }
    const width = sideOf(r);
    const sheet = (this.sheets[side] ??= new THREE.WebGLRenderTarget(width, Math.round((width * AREA.h) / AREA.w), {
      depthBuffer: false,
      generateMipmaps: true,
      minFilter: THREE.LinearMipmapLinearFilter,
      anisotropy: 8,
      colorSpace: THREE.SRGBColorSpace,
    }));
    const p = (this.press ??= makePress());
    const pu = p.material.uniforms;
    pu.uSkin.value = U.uSkin.value;
    pu.uBackSide.value = side === "back";
    const before = r.getRenderTarget();
    const auto = r.autoClear;
    const alpha = r.getClearAlpha();
    r.setRenderTarget(sheet);
    r.setClearAlpha(0);
    r.autoClear = false;
    r.clear();
    sheet.texture.generateMipmaps = false;
    const drawn = stickers.filter((s) => this.art(s));
    drawn.forEach((s, i) => {
      pu.uArt.value = (this.arts.get(artKey(s)) as Drawn).texture;
      place(p.material.uniforms as unknown as Placed, this.skin!, s);
      p.quad.position.set(s.x, s.z, 0);
      p.quad.scale.setScalar(s.size * 1.6);
      // The smaller copies once, after the last one.
      sheet.texture.generateMipmaps = i === drawn.length - 1;
      r.render(p.scene, p.camera);
    });
    sheet.texture.generateMipmaps = true;
    r.setRenderTarget(before);
    r.setClearAlpha(alpha);
    r.autoClear = auto;
    uniform.value = sheet.texture;
  }

  /** The pictures aren't needed once they're combined. */
  private forget() {
    for (const [key, d] of this.arts) {
      if (d === "loading") continue;
      d?.texture.dispose();
      this.arts.delete(key);
    }
  }

  dispose() {
    this.editing = false;
    this.forget();
    for (const side of SIDES) this.sheets[side]?.dispose();
    this.uniforms.uSkin.value.dispose();
    this.press?.material.dispose();
    this.press?.quad.geometry.dispose();
  }
}

/** What presses one sticker into a side's picture: a square over its spot. */
function makePress() {
  const material = new THREE.ShaderMaterial({
    uniforms: { ...placed(), uArt: { value: null }, uSkin: { value: null }, uBackSide: { value: false } },
    vertexShader: /* glsl */ `
      varying vec3 p;
      void main() {
        vec4 at = modelMatrix * vec4(position, 1.0);
        p = vec3(at.x, 0.0, at.y);
        gl_Position = vec4((at.xy - vec2(${n(AREA.x)}, ${n(AREA.z)}) + 0.5) / vec2(${n(AREA.w)}, ${n(AREA.h)}) * 2.0 - 1.0, 0.0, 1.0);
      }`,
    fragmentShader: /* glsl */ `
      varying vec3 p;
      uniform sampler2D uArt;
      uniform sampler2D uSkin;
      uniform bool uBackSide;
      ${PLACE_GLSL}
      void main() {
        vec2 skin = texture2D(uSkin, ${SKIN_UV}).rg;
        vec4 c = stickerAt(uArt, vec3(p.x, uBackSide ? skin.g : skin.r, p.z));
        gl_FragColor = vec4(c.rgb * c.a, c.a);
      }`,
    depthTest: false,
    depthWrite: false,
    transparent: true,
    side: THREE.DoubleSide,
    blending: THREE.CustomBlending,
    blendSrc: THREE.OneFactor,
    blendDst: THREE.OneMinusSrcAlphaFactor,
  });
  const scene = new THREE.Scene();
  const quad = new THREE.Mesh(new THREE.PlaneGeometry(1, 1), material);
  quad.frustumCulled = false;
  scene.add(quad);
  return { scene, camera: new THREE.OrthographicCamera(), quad, material };
}
