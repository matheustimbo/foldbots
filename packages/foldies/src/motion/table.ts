import { motionData } from '../generated/motion.ts';
import type { MotionTable } from './types.ts';

/** The approved motion study, read from data/motion.json. Units: a 100 × 100 box, ms, degrees, scale deltas. */
export const motion: MotionTable = motionData;
