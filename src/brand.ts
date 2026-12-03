import release from '../package.json';

export const BRAND = {
  name: "KHAZ'VER",
  subtitle: 'Персональное рабочее пространство',
  motto: 'Порядок, рождённый из хаоса',
  version: release.releaseVersion,
} as const;
