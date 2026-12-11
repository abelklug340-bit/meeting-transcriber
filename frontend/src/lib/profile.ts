/**
 * What the person uses SpOken for. It picks the default notes template and
 * offers a starter vocabulary. Kept in localStorage so it can be read at once.
 */
export type Profile = 'insurance' | 'sales' | 'general';

const PROFILE_KEY = 'spoken.profile';
const TRY_IT_KEY = 'spoken.tryItDone';

export const PROFILES: { id: Profile; title: string; detail: string }[] = [
  { id: 'insurance', title: 'Insurance sales', detail: 'Notes capture coverage, plans quoted and what was disclosed.' },
  { id: 'sales', title: 'Other sales', detail: 'Notes capture needs, objections, commitments and the next step.' },
  { id: 'general', title: 'Meetings and everything else', detail: 'Notes capture decisions, action items and open questions.' },
];

const TEMPLATE_FOR: Record<Profile, string> = {
  insurance: 'insurance_sales_call',
  sales: 'sales_call',
  general: 'standard_meeting',
};

/**
 * Carrier and product names for the insurance profile. Plain terms only fix
 * spelling and capitals; the few "heard => correct" lines are mishearings that
 * are safe to assume on an insurance call.
 */
export const INSURANCE_VOCABULARY: string[] = [
  'etna => Aetna',
  'wife insurance => life insurance',
  'signa => Cigna',
  'Aetna',
  'Cigna',
  'Humana',
  'UnitedHealthcare',
  'united health care => UnitedHealthcare',
  'Blue Cross Blue Shield',
  'Kaiser Permanente',
  'Medicare',
  'Medicaid',
  'Medicare Advantage',
  'Medigap',
  'HMO',
  'PPO',
  'HSA',
  'ACA',
];

function read(key: string): string | null {
  try {
    return typeof window === 'undefined' ? null : window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

function write(key: string, value: string): void {
  try {
    window.localStorage.setItem(key, value);
  } catch {
    // Private mode or a full disk: the choice just does not stick.
  }
}

export function getProfile(): Profile | null {
  const value = read(PROFILE_KEY);
  return value === 'insurance' || value === 'sales' || value === 'general' ? value : null;
}

export function setProfile(profile: Profile): void {
  write(PROFILE_KEY, profile);
}

/** The notes template used when none has been picked for a call. */
export function defaultTemplateId(): string {
  return TEMPLATE_FOR[getProfile() ?? 'sales'];
}

/** Adds lines that are not already there, ignoring case. Returns the same list when nothing is new. */
export function mergeVocabulary(current: string[], additions: string[]): string[] {
  const seen = new Set(current.map((line) => line.trim().toLowerCase()));
  const fresh = additions.filter((line) => !seen.has(line.trim().toLowerCase()));
  return fresh.length === 0 ? current : [...current, ...fresh];
}

export const tryItDone = (): boolean => read(TRY_IT_KEY) === '1';
export const markTryItDone = (): void => write(TRY_IT_KEY, '1');
