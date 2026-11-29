import type { XsGameBuild } from './xs-environment';

interface CatalogBuiltin {
  name: string;
  builds: readonly string[];
}

const catalogs = Object.values(
  import.meta.glob<{ builtins: readonly CatalogBuiltin[] }>(
    '../../../../crates/xs-analysis/data/xs-builtins-v1.json',
    { eager: true, import: 'default' },
  ),
);

const names = new Map<XsGameBuild | null, ReadonlySet<string>>();

export function xsBuiltInNames(build: XsGameBuild | null): ReadonlySet<string> {
  let known = names.get(build);
  if (!known) {
    known = new Set(
      catalogs
        .flatMap((catalog) => catalog.builtins)
        .filter((builtin) => build === null || builtin.builds.includes(build))
        .map((builtin) => builtin.name),
    );
    names.set(build, known);
  }
  return known;
}
