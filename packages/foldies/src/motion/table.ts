import type { MotionTable } from './types.ts';

// The approved motion study of the Foldies, as data. Units: a 100 × 100 box, ms, degrees, scale deltas.
export const motion = {
  curves: {
    linear: [0, 0, 1, 1],
    smooth: [0.45, 0, 0.55, 1],
    out: [0.22, 1, 0.36, 1],
    in: [0.55, 0, 1, 0.45],
    overshoot: [0.34, 1.56, 0.64, 1],
  },
  springs: {
    pose: { k: 140, c: 20 },
    gaze: { k: 190, c: 22 },
    jelly: { k: 320, c: 13 },
  },
  foldColors: { cream: "#FFF6E6", lime: "#B4F06A", green: "#7DDC8A", gray: "#C5CAD1", red: "#F2777A" },
  fold: {
    rest: [57, 91, 56, 72.5, 65.25, 64.25, 74.5, 56, 94, 58, 94, 58, 94, 58, 75.5, 74.5, 57, 91],
    open: [57, 91, 45, 90, 54, 66, 65, 46, 90, 54, 96, 55, 94, 61, 91, 89, 57, 91],
  },
  flip: {
    track: { channel: "foldClose", keys: [[0, 1], [150, 0, "in"], [430, 1, "overshoot"]] },
    swapAt: 150,
  },
  blink: {
    interval: [3200, 5200],
    tracks: [
      { channel: "eyeOpen", keys: [[0, 0], [60, -0.94], [120, 0]] },
    ],
  },
  smallAmp: 0.6,
  guided: {
    longPressMs: 480,
    longPressLean: 6,
    tapWindowMs: 1200,
    dragThresholdPx: 8,
    scrollThreshold: 0.8,
    boredom: { demo: [12000, 30000, 50000], app: [120000, 900000, 2400000] },
  },
  temperaments: {
    calm: {
      amp: 0.75,
      pace: 0.8,
      spring: 0.8,
      tapsToDizzy: 6,
      lean: 0.25,
      patience: 0.8,
      variants: { petting: "pettingMelt" },
    },
    shy: {
      amp: 0.85,
      pace: 1,
      spring: 1,
      tapsToDizzy: 4,
      lean: 0.15,
      patience: 1.2,
      variants: { arrive: "arriveShy" },
    },
    lively: {
      amp: 1.3,
      pace: 1.25,
      spring: 1.3,
      tapsToDizzy: 3,
      lean: 0.4,
      patience: 0.6,
      variants: { petting: "pettingGiggle" },
    },
    curious: {
      amp: 1,
      pace: 1,
      spring: 1.1,
      tapsToDizzy: 5,
      lean: 1,
      patience: 1,
      variants: {  },
    },
  },
  states: {
    idle: {
      pose: {  },
      eyes: "open",
      mouth: null,
      fold: { color: "cream", sign: null },
      cycle: {
        period: 9000,
        tracks: [
          { channel: "gazeX", keys: [[0, 0], [5200, 0], [5500, 0.55], [6600, 0.55], [6900, 0]] },
          { channel: "faceX", keys: [[0, 0], [5200, 0], [5500, 2], [6600, 2], [6900, 0]] },
          {
            channel: "bodyScaleY",
            keys: [[0, 0], [2250, 0.012], [4500, 0], [6750, 0.012], [9000, 0]],
            minSize: 96,
          },
        ],
      },
      entry: null,
    },
    thinking: {
      pose: { gazeX: -0.55, gazeY: -0.75, mouthCurve: -0.8, mouthX: -2.5, faceY: -1, foldOpen: 0.85 },
      eyes: "open",
      mouth: null,
      fold: { color: "cream", sign: "bubble" },
      cycle: {
        period: 2600,
        reducedFrame: 1300,
        tracks: [
          { channel: "bodyTilt", keys: [[0, -2.5], [1300, 2.5], [2600, -2.5]] },
          { channel: "gazeX", keys: [[0, 0], [1300, 0.2], [2600, 0]] },
          { channel: "signPhase", keys: [[0, 0], [700, 0.5], [2200, 0.9], [2600, 1]], ease: "linear" },
          { channel: "signScale", keys: [[0, 0], [900, 0], [1500, 0.14], [2100, 0]] },
        ],
      },
      entry: null,
    },
    working: {
      pose: { gazeX: 0.35, gazeY: 0.55, faceY: 1, foldOpen: 1 },
      eyes: "open",
      mouth: null,
      fold: { color: "cream", sign: "dots" },
      cycle: {
        period: 900,
        tracks: [
          {
            channel: "signTilt",
            keys: [[0, 0], [250, 120], [300, 120], [550, 240], [600, 240], [850, 360], [900, 360]],
          },
          { channel: "faceX", keys: [[0, 0], [300, 1], [600, 0], [900, 0]] },
        ],
      },
      entry: null,
    },
    writing: {
      pose: { gazeY: 0.05, foldOpen: 1 },
      eyes: "open",
      mouth: null,
      fold: { color: "cream", sign: "lines" },
      cycle: {
        period: 1400,
        reducedFrame: 1100,
        tracks: [
          {
            channel: "mouthOpen",
            keys: [[0, 0.15], [140, 0.6], [300, 0.2], [460, 0.55], [620, 0.12], [800, 0.5], [1000, 0.15], [1400, 0.15]],
          },
          { channel: "signPhase", keys: [[0, 0], [1100, 1], [1400, 1]], ease: "linear" },
          { channel: "bodyY", keys: [[0, 0], [140, -0.6], [300, 0], [460, -0.5], [620, 0], [1400, 0]] },
        ],
      },
      entry: null,
    },
    awaitingApproval: {
      pose: { foldOpen: 1 },
      eyes: "open",
      mouth: "dot",
      fold: { color: "lime", sign: "exclamation" },
      cycle: {
        period: 3000,
        tracks: [
          { channel: "bodyY", keys: [[0, 0], [180, -4], [360, 0], [3000, 0]] },
          { channel: "signTilt", keys: [[0, 0], [180, -8], [360, 0], [3000, 0]] },
        ],
      },
      entry: null,
    },
    asking: {
      pose: { rightEyeX: -3, rightEyeY: -5, foldOpen: 1 },
      eyes: "open",
      mouth: null,
      fold: { color: "lime", sign: "question" },
      cycle: {
        period: 3200,
        tracks: [
          { channel: "faceX", keys: [[0, -3], [800, 3], [1600, 3], [2400, -3], [3200, -3]] },
          { channel: "gazeX", keys: [[0, -0.4], [800, 0.4], [1600, 0.4], [2400, -0.4], [3200, -0.4]] },
        ],
      },
      entry: null,
    },
    done: {
      pose: { mouthCurve: 0.35, foldOpen: 1 },
      eyes: "happy",
      mouth: null,
      fold: { color: "green", sign: "check" },
      cycle: null,
      entry: [
        { channel: "bodyY", keys: [[0, 0], [200, -6], [400, 0]] },
        { channel: "signScale", keys: [[0, -0.4], [300, 0.1, "out"], [420, 0]] },
      ],
    },
    paused: {
      pose: { bodyY: 3, pauseTint: 1, faceY: 1, foldOpen: 1 },
      eyes: "sleepy",
      mouth: null,
      fold: { color: "gray", sign: "bars" },
      cycle: null,
      entry: null,
    },
    error: {
      pose: { foldOpen: 1 },
      eyes: "cross",
      mouth: "dot",
      fold: { color: "red", sign: "cross" },
      cycle: null,
      entry: [
        { channel: "bodyX", keys: [[0, 0], [90, -4], [180, 4], [270, -3], [360, 0]], ease: "linear" },
      ],
    },
    rateLimited: {
      pose: { gazeX: 0.55, gazeY: -0.35, bodyY: 1, mouthCurve: -0.6, foldOpen: 1 },
      eyes: "open",
      mouth: null,
      fold: { color: "cream", sign: "hourglass" },
      cycle: {
        period: 3000,
        tracks: [
          { channel: "signTilt", keys: [[0, 0], [2300, 0], [3000, 180]] },
        ],
      },
      entry: null,
    },
  },
  reactions: {
    arrive: {
      group: "base",
      duration: 420,
      cooldown: 2500,
      tracks: [
        { channel: "bodyScaleY", keys: [[0, 0], [140, 0.07, "out"], [420, 0]] },
        { channel: "bodyScaleX", keys: [[0, 0], [140, -0.03, "out"], [420, 0]] },
        { channel: "eyeSize", keys: [[0, 0], [120, 0.14, "out"], [420, 0]] },
        { channel: "foldPeek", keys: [[0, 0], [140, 0.16, "out"], [420, 0]] },
      ],
      reduced: null,
    },
    arriveShy: {
      group: "delight",
      duration: 1400,
      cooldown: 2500,
      tracks: [
        { channel: "bodyScaleY", keys: [[0, 0], [140, 0.05, "out"], [420, 0]] },
        { channel: "eyeSize", keys: [[0, 0], [120, 0.12, "out"], [420, 0]] },
        { channel: "gazeAvert", keys: [[0, 0], [350, 0], [550, 1], [1200, 1], [1400, 0]] },
        { channel: "blush", keys: [[0, 0], [400, 0], [600, 0.9], [1200, 0.9], [1400, 0]] },
      ],
      reduced: {
        pose: { blush: 0.9 },
        duration: 1000,
      },
    },
    tap: {
      group: "base",
      duration: 560,
      cooldown: 0,
      tracks: [
        { channel: "bodyScaleX", keys: [[0, 0], [70, 0.16, "out"], [220, -0.07], [380, 0.02], [560, 0]] },
        { channel: "bodyScaleY", keys: [[0, 0], [70, -0.18, "out"], [220, 0.1], [380, -0.03], [560, 0]] },
        { channel: "bodyY", keys: [[0, 0], [70, 0], [230, -7], [400, 0], [480, -1], [560, 0]] },
        { channel: "eyeShape", keys: [[0, "squeeze"], [160, null]] },
        { channel: "foldPeek", keys: [[0, 0], [90, 0.25, "out"], [400, 0]] },
      ],
      reduced: null,
    },
    dizzy: {
      group: "base",
      duration: 1700,
      cooldown: 3000,
      tracks: [
        { channel: "eyeShape", keys: [[0, "spiral"], [1300, null]] },
        { channel: "eyeSpin", keys: [[0, 0], [1300, 720]], ease: "linear", fixed: true },
        {
          channel: "bodyTilt",
          keys: [[0, 0], [200, 9], [450, -8], [700, 6], [950, -4], [1200, 2], [1450, 0]],
        },
        { channel: "bodyScaleX", keys: [[0, 0], [150, 0.05], [1300, 0]] },
        { channel: "mouthOpen", keys: [[0, 0.4], [1200, 0.4], [1300, 0]] },
        { channel: "mouthCurve", keys: [[0, 0], [1250, 0], [1350, -1.4], [1600, -1.4], [1700, 0]] },
      ],
      reduced: null,
    },
    shakeOff: {
      group: "base",
      duration: 380,
      cooldown: 0,
      tracks: [
        { channel: "bodyTilt", keys: [[0, 0], [95, 5], [190, -5], [285, 2], [380, 0]] },
        { channel: "foldPeek", keys: [[0, 0], [95, 0.2], [380, 0]] },
      ],
      reduced: null,
    },
    released: {
      group: "delight",
      duration: 500,
      cooldown: 0,
      tracks: [
        { channel: "eyeOpen", keys: [[0, 0], [200, 0], [260, -0.9], [340, 0]] },
        { channel: "eyeSize", keys: [[0, 0], [150, 0.1], [500, 0]] },
      ],
      reduced: null,
    },
    typingPause: {
      group: "base",
      duration: 900,
      cooldown: 2500,
      tracks: [
        { channel: "bodyTilt", keys: [[0, 0], [220, 7], [650, 7], [900, 0]] },
        { channel: "mouthOpen", keys: [[0, 0], [220, 0.3], [650, 0.3], [900, 0]] },
        { channel: "eyeSize", keys: [[0, 0], [220, 0.1], [650, 0.1], [900, 0]] },
      ],
      reduced: null,
    },
    received: {
      group: "base",
      duration: 520,
      cooldown: 0,
      tracks: [
        { channel: "bodyScaleY", keys: [[0, 0], [60, -0.1, "out"], [200, 0.05], [520, 0]] },
        { channel: "bodyScaleX", keys: [[0, 0], [60, 0.08, "out"], [200, -0.03], [520, 0]] },
        { channel: "foldPeek", keys: [[0, 0], [80, 0.35, "out"], [420, 0]] },
        { channel: "eyeSize", keys: [[0, 0], [80, 0.12], [520, 0]] },
      ],
      reduced: {
        pose: { foldPeek: 0.3 },
        duration: 400,
      },
    },
    seek: {
      group: "base",
      duration: 2800,
      cooldown: 0,
      tracks: [
        {
          channel: "gazeX",
          keys: [[0, 0], [350, -0.85], [1000, -0.85], [1350, 0.85], [2000, 0.85], [2300, 0]],
        },
        { channel: "faceX", keys: [[0, 0], [350, -2], [1000, -2], [1350, 2], [2000, 2], [2300, 0]] },
        { channel: "foldPeek", keys: [[0, 0], [2300, 0], [2500, 0.18, "out"], [2800, 0]] },
      ],
      reduced: null,
    },
    wake: {
      group: "base",
      duration: 700,
      cooldown: 0,
      tracks: [
        { channel: "eyeSize", keys: [[0, 0.3], [700, 0, "out"]] },
        { channel: "bodyY", keys: [[0, 0], [150, -6], [420, 0]] },
        { channel: "foldPeek", keys: [[0, 0], [120, 0.3], [500, 0]] },
      ],
      reduced: null,
    },
    allCaps: {
      group: "delight",
      duration: 700,
      cooldown: 0,
      tracks: [
        { channel: "bodyTilt", keys: [[0, 0], [120, -7, "out"], [700, 0]] },
        { channel: "bodyX", keys: [[0, 0], [120, -3, "out"], [700, 0]] },
        { channel: "eyeSize", keys: [[0, 0], [100, 0.28, "out"], [700, 0]] },
        { channel: "foldPeek", keys: [[0, 0], [80, 0.3], [500, 0]] },
        { channel: "mouthOpen", keys: [[0, 0], [100, 0.5], [600, 0]] },
      ],
      reduced: null,
    },
    erasedAll: {
      group: "delight",
      duration: 1100,
      cooldown: 0,
      tracks: [
        { channel: "eyeOpen", keys: [[0, 0], [500, 0], [560, -0.95], [640, 0]] },
        { channel: "bodyScaleY", keys: [[0, 0], [600, 0], [750, 0.05], [1100, 0]] },
        { channel: "faceY", keys: [[0, 0], [600, 0], [750, -1.5], [1100, 0]] },
      ],
      reduced: null,
    },
    pastedLong: {
      group: "inform",
      duration: 1000,
      cooldown: 0,
      tracks: [
        { channel: "bodyScaleY", keys: [[0, 0], [120, -0.14, "out"], [500, -0.05], [1000, 0]] },
        { channel: "bodyScaleX", keys: [[0, 0], [120, 0.1, "out"], [500, 0.03], [1000, 0]] },
        { channel: "eyeSize", keys: [[0, 0], [100, 0.25], [1000, 0]] },
        { channel: "mouthOpen", keys: [[0, 0], [100, 0.6], [700, 0.2], [1000, 0]] },
      ],
      reduced: null,
    },
    attached: {
      group: "delight",
      duration: 1100,
      cooldown: 0,
      tracks: [
        { channel: "foldPeek", keys: [[0, 0], [220, 0.55, "out"], [700, 0.55], [1100, 0]] },
        { channel: "eyeSize", keys: [[0, 0], [200, 0.1], [1100, 0]] },
      ],
      reduced: {
        pose: { foldPeek: 0.5 },
        duration: 900,
      },
    },
    stroke: {
      group: "delight",
      duration: 1300,
      cooldown: 3000,
      tracks: [
        { channel: "bodyY", keys: [[0, 0], [180, -4], [450, 0]] },
        { channel: "blush", keys: [[0, 0], [140, 0.45], [900, 0.45], [1300, 0]] },
        { channel: "fxHeart", keys: [[0, 0.001], [1250, 1], [1251, 0]], ease: "linear", fixed: true },
      ],
      reduced: {
        pose: { blush: 1 },
        eyes: "happy",
        duration: 1200,
      },
      distance: 26,
    },
    thanked: {
      group: "delight",
      duration: 1800,
      cooldown: 20000,
      tracks: [
        { channel: "blush", keys: [[0, 0], [200, 1], [1400, 1], [1800, 0]] },
        { channel: "eyeShape", keys: [[0, "happy"], [1400, null]] },
        { channel: "fxHeart", keys: [[0, 0.001], [1600, 1], [1601, 0]], ease: "linear", fixed: true },
        { channel: "bodyY", keys: [[0, 0], [150, -3], [350, 0]] },
      ],
      reduced: {
        pose: { blush: 1 },
        eyes: "happy",
        duration: 1400,
      },
    },
    mentioned: {
      group: "inform",
      duration: 600,
      cooldown: 1500,
      tracks: [
        { channel: "foldPeek", keys: [[0, 0], [100, 0.32, "out"], [450, 0]] },
        { channel: "eyeSize", keys: [[0, 0], [100, 0.15], [600, 0]] },
        { channel: "bodyY", keys: [[0, 0], [120, -2.5], [320, 0]] },
      ],
      reduced: {
        pose: { foldPeek: 0.3 },
        duration: 800,
      },
    },
    approved: {
      group: "inform",
      duration: 800,
      cooldown: 0,
      tracks: [
        { channel: "bodyY", keys: [[0, 0], [180, -8], [420, 0]] },
        { channel: "bodyScaleY", keys: [[0, 0], [60, -0.08], [180, 0.06], [420, 0]] },
        { channel: "eyeShape", keys: [[0, "happy"], [600, null]] },
      ],
      reduced: {
        pose: {  },
        eyes: "happy",
        duration: 600,
      },
    },
    declined: {
      group: "inform",
      duration: 1000,
      cooldown: 0,
      tracks: [
        { channel: "bodyTilt", keys: [[0, 0], [160, 4], [320, 0]] },
        { channel: "bodyY", keys: [[0, 0], [200, 2], [1000, 0]] },
        { channel: "mouthCurve", keys: [[0, 0], [200, -0.6], [800, -0.6], [1000, 0]] },
        { channel: "eyeOpen", keys: [[0, 0], [200, -0.3], [800, -0.3], [1000, 0]] },
      ],
      reduced: null,
    },
    failedAgain: {
      group: "inform",
      duration: 520,
      cooldown: 0,
      tracks: [
        {
          channel: "bodyX",
          keys: [[0, 0], [80, -6], [160, 6], [240, -5], [320, 4], [400, -2], [520, 0]],
          ease: "linear",
        },
      ],
      reduced: null,
    },
    streak: {
      group: "delight",
      duration: 1400,
      cooldown: 600000,
      tracks: [
        { channel: "bodySpin", keys: [[0, 0], [150, -10], [850, 360], [1400, 360]], fixed: true },
        { channel: "bodyY", keys: [[0, 0], [150, 2], [450, -10], [850, 0]] },
        { channel: "fxSparkle", keys: [[0, 0], [400, 0.001], [1300, 1, "out"], [1301, 0]], fixed: true },
        { channel: "eyeShape", keys: [[0, "happy"], [1300, null]] },
      ],
      reduced: {
        pose: {  },
        eyes: "happy",
        duration: 1200,
      },
    },
    sendsNote: {
      group: "inform",
      duration: 500,
      cooldown: 0,
      tracks: [
        { channel: "foldPeek", keys: [[0, 0], [120, 0.45, "out"], [500, 0]] },
        { channel: "bodyScaleY", keys: [[0, 0], [100, 0.05], [400, 0]] },
      ],
      reduced: {
        pose: { foldPeek: 0.4 },
        duration: 500,
      },
    },
    calledInChannel: {
      group: "inform",
      duration: 900,
      cooldown: 5000,
      tracks: [
        { channel: "foldPeek", keys: [[0, 0], [120, 0.4, "out"], [600, 0]] },
        { channel: "bodyY", keys: [[0, 0], [150, -4], [400, 0]] },
        { channel: "gazeX", keys: [[0, 0], [150, 0.7], [700, 0.7], [900, 0]] },
        { channel: "gazeY", keys: [[0, 0], [150, -0.7], [700, -0.7], [900, 0]] },
      ],
      reduced: {
        pose: { foldPeek: 0.4 },
        duration: 800,
      },
    },
    wokeByRoutine: {
      group: "delight",
      duration: 1600,
      cooldown: 0,
      tracks: [
        { channel: "eyeShape", keys: [[0, "sleepy"], [500, null]] },
        { channel: "eyeOpen", keys: [[0, 0], [500, -0.6], [1100, -0.3], [1600, 0]] },
        { channel: "mouthOpen", keys: [[0, 0], [200, 0], [650, 0.9], [1100, 0]] },
        { channel: "bodyScaleY", keys: [[0, 0], [650, 0.1], [1100, -0.03], [1300, 0]] },
        { channel: "bodyScaleX", keys: [[0, 0], [650, -0.05], [1100, 0.02], [1300, 0]] },
        { channel: "bodyTilt", keys: [[0, 0], [1100, 0], [1200, 3], [1300, -3], [1400, 0]] },
      ],
      reduced: null,
    },
    reconnected: {
      group: "inform",
      duration: 900,
      cooldown: 0,
      tracks: [
        { channel: "bodyTilt", keys: [[0, 0], [100, 6], [220, -6], [340, 4], [460, -2], [600, 0]] },
        { channel: "eyeSize", keys: [[0, 0], [100, 0.2], [900, 0]] },
        { channel: "foldPeek", keys: [[0, 0], [120, 0.3], [600, 0]] },
      ],
      reduced: null,
    },
    welcomeBack: {
      group: "inform",
      duration: 1100,
      cooldown: 0,
      tracks: [
        { channel: "bodyY", keys: [[0, 0], [160, -7], [380, 0], [520, -2], [660, 0]] },
        { channel: "eyeShape", keys: [[0, "happy"], [800, null]] },
        { channel: "foldPeek", keys: [[0, 0], [200, 0.35], [800, 0]] },
        { channel: "bodyTilt", keys: [[0, 0], [200, -4], [500, 3], [800, 0]] },
      ],
      reduced: null,
    },
    hasNews: {
      group: "inform",
      duration: 520,
      cooldown: 0,
      tracks: [
        { channel: "foldPeek", keys: [[0, 0], [120, 0.5, "out"], [520, 0]] },
        { channel: "bodyY", keys: [[0, 0], [120, -3], [320, 0]] },
      ],
      reduced: {
        pose: { foldPeek: 0.4 },
        duration: 600,
      },
    },
    noticesNeighbour: {
      group: "delight",
      duration: 1400,
      cooldown: 0,
      tracks: [
        { channel: "blush", keys: [[0, 0], [500, 0], [700, 0.6], [1200, 0.6], [1400, 0]] },
      ],
      reduced: null,
    },
  },
  modifiers: {
    typing: {
      group: "base",
      pose: { faceY: 2.5, bodyScaleY: -0.02, eyeSize: 0.05 },
      eyes: null,
      cycle: null,
      enter: 200,
      leave: 400,
      reduced: {
        pose: {  },
      },
    },
    petting: {
      group: "base",
      pose: { blush: 0.9, bodyScaleY: -0.04, bodyScaleX: 0.03 },
      eyes: "happy",
      cycle: {
        period: 900,
        tracks: [
          { channel: "bodyTilt", keys: [[0, -1.5], [450, 1.5], [900, -1.5]] },
        ],
      },
      enter: 180,
      leave: 250,
      reduced: {
        pose: { blush: 0.9 },
        eyes: "happy",
      },
    },
    pettingMelt: {
      group: "delight",
      pose: { blush: 0.6, bodyScaleY: -0.1, bodyScaleX: 0.07, bodyY: 2 },
      eyes: "sleepy",
      cycle: {
        period: 2400,
        tracks: [
          { channel: "bodyScaleY", keys: [[0, 0], [1200, -0.02], [2400, 0]] },
        ],
      },
      enter: 400,
      leave: 300,
      reduced: {
        pose: { blush: 0.6 },
        eyes: "sleepy",
      },
    },
    pettingGiggle: {
      group: "delight",
      pose: { blush: 0.7, mouthOpen: 0.5 },
      eyes: "happy",
      cycle: {
        period: 220,
        tracks: [
          { channel: "bodyTilt", keys: [[0, -3], [110, 3], [220, -3]], ease: "linear" },
          { channel: "bodyY", keys: [[0, 0], [110, -1], [220, 0]] },
        ],
      },
      enter: 120,
      leave: 200,
      reduced: {
        pose: { blush: 0.7 },
        eyes: "happy",
      },
    },
    dragged: {
      group: "delight",
      pose: { mouthOpen: 0.3, eyeSize: 0.1 },
      eyes: null,
      cycle: null,
      enter: 120,
      leave: 300,
      reduced: {
        pose: {  },
      },
    },
    drowsy: {
      group: "base",
      pose: { eyeOpen: -0.5, faceY: 1.5, bodyY: 1 },
      eyes: null,
      cycle: {
        period: 4200,
        tracks: [
          { channel: "bodyTilt", keys: [[0, 0], [2600, 0], [3100, 3.5], [3400, 0.5], [4200, 0]] },
          { channel: "eyeOpen", keys: [[0, 0], [2600, 0], [3100, -0.4], [3500, 0], [4200, 0]] },
        ],
      },
      enter: 1200,
      leave: 200,
      reduced: {
        pose: { eyeOpen: -0.5 },
      },
      onlyIn: "idle",
    },
    asleep: {
      group: "base",
      pose: { bodyY: 2, mouthCurve: -0.3 },
      eyes: "sleepy",
      cycle: {
        period: 3600,
        tracks: [
          { channel: "bodyScaleY", keys: [[0, 0], [1800, 0.025], [3600, 0]] },
          { channel: "fxSleep", keys: [[0, 0.001], [3600, 1]], ease: "linear", fixed: true },
        ],
      },
      enter: 800,
      leave: 150,
      reduced: {
        pose: {  },
        eyes: "sleepy",
      },
      onlyIn: "idle",
    },
    forgotten: {
      group: "inform",
      pose: { foldOpen: 0.18 },
      eyes: null,
      cycle: {
        period: 8000,
        tracks: [
          { channel: "bodyY", keys: [[0, 0], [240, -2.5], [480, 0], [8000, 0]] },
          { channel: "signTilt", keys: [[0, 0], [240, -10], [480, 0], [8000, 0]] },
        ],
      },
      enter: 400,
      leave: 300,
      reduced: {
        pose: { foldOpen: 0.18 },
      },
      onlyIn: "awaitingApproval",
      silencesStateCycle: true,
    },
    longTask: {
      group: "inform",
      pose: { eyeOpen: -0.15 },
      eyes: null,
      cycle: {
        period: 5000,
        tracks: [
          {
            channel: "fxSweat",
            keys: [[0, 0], [3000, 0], [3001, 0.001], [5000, 1]],
            ease: "linear",
            fixed: true,
          },
        ],
      },
      enter: 600,
      leave: 300,
      reduced: {
        pose: { fxSweat: 0.4, eyeOpen: -0.15 },
      },
      onlyIn: "working",
      statePace: 0.55,
    },
    asksForHelp: {
      group: "inform",
      pose: { eyeSize: 0.18, mouthCurve: -1.3 },
      eyes: "open",
      cycle: {
        period: 4000,
        tracks: [
          { channel: "fxSweat", keys: [[0, 0.001], [2500, 1], [4000, 1]], ease: "linear", fixed: true },
        ],
      },
      enter: 300,
      leave: 300,
      reduced: {
        pose: { eyeSize: 0.18, mouthCurve: -1.3, fxSweat: 0.4 },
        eyes: "open",
      },
      onlyIn: "error",
      fixedGaze: [0, 0.1],
    },
    contextFull: {
      group: "inform",
      pose: {
        bodyScaleX: 0.07,
        bodyScaleY: -0.03,
        blush: 0.5,
        mouthCurve: -0.6,
        eyeOpen: -0.15,
        foldOpen: -0.25,
      },
      eyes: null,
      cycle: {
        period: 2200,
        tracks: [
          { channel: "bodyScaleX", keys: [[0, 0], [1100, 0.015], [2200, 0]] },
        ],
      },
      enter: 600,
      leave: 400,
      reduced: {
        pose: { bodyScaleX: 0.07, blush: 0.5, mouthCurve: -0.6 },
      },
    },
  },
} as const satisfies MotionTable;
