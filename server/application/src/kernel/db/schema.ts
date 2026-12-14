export const CODIAL_DB_SCHEMA_VERSION = 1;

export const CODIAL_DB_DDL = `
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS meta (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

-- L0: 工程与数据库表快照
CREATE TABLE IF NOT EXISTS projects (
  id TEXT PRIMARY KEY,
  name TEXT,
  path TEXT NOT NULL,
  stacks_json TEXT NOT NULL DEFAULT '[]',
  unit_count INTEGER NOT NULL DEFAULT 0,
  route_count INTEGER NOT NULL DEFAULT 0,
  table_count INTEGER NOT NULL DEFAULT 0,
  errors_json TEXT,
  scanned_at TEXT
);

CREATE TABLE IF NOT EXISTS scan_runs (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project_id TEXT,
  facts_version INTEGER NOT NULL,
  unit_count INTEGER NOT NULL DEFAULT 0,
  started_at TEXT NOT NULL,
  finished_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS db_tables (
  key TEXT PRIMARY KEY,
  db TEXT,
  schema_name TEXT,
  comment TEXT,
  column_count INTEGER NOT NULL DEFAULT 0,
  raw_json TEXT NOT NULL
);

-- L1: 基础分类层（类、方法、字段、边、覆写）
CREATE TABLE IF NOT EXISTS units (
  id TEXT PRIMARY KEY,
  project_id TEXT NOT NULL,
  stack TEXT NOT NULL,
  fqn TEXT NOT NULL,
  file TEXT NOT NULL,
  kind TEXT NOT NULL,
  category TEXT NOT NULL,
  layer TEXT,
  role_source TEXT,
  method_count INTEGER NOT NULL DEFAULT 0,
  field_count INTEGER NOT NULL DEFAULT 0,
  file_hash TEXT,
  raw_json TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_units_proj_layer ON units(project_id, layer);
CREATE INDEX IF NOT EXISTS idx_units_proj_cat ON units(project_id, category);
CREATE INDEX IF NOT EXISTS idx_units_file ON units(project_id, file);

CREATE TABLE IF NOT EXISTS unit_methods (
  unit_id TEXT NOT NULL,
  name TEXT NOT NULL,
  signature TEXT,
  visibility TEXT,
  helper INTEGER NOT NULL DEFAULT 0,
  ord INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (unit_id, name, ord)
);

CREATE TABLE IF NOT EXISTS unit_fields (
  unit_id TEXT NOT NULL,
  name TEXT NOT NULL,
  type TEXT,
  required INTEGER NOT NULL DEFAULT 0,
  comment TEXT,
  ord INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (unit_id, name, ord)
);

CREATE TABLE IF NOT EXISTS method_edges (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  from_node TEXT NOT NULL,
  to_node TEXT NOT NULL,
  from_unit TEXT NOT NULL,
  to_unit TEXT NOT NULL,
  via TEXT NOT NULL,
  confidence REAL NOT NULL DEFAULT 0.9
);

CREATE INDEX IF NOT EXISTS idx_method_edges_from ON method_edges(from_unit);
CREATE INDEX IF NOT EXISTS idx_method_edges_to ON method_edges(to_unit);

CREATE TABLE IF NOT EXISTS code_links (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  from_id TEXT NOT NULL,
  to_id TEXT NOT NULL,
  kind TEXT NOT NULL,
  via TEXT,
  confidence REAL NOT NULL DEFAULT 1.0,
  table_key TEXT,
  note TEXT
);

CREATE INDEX IF NOT EXISTS idx_code_links_from ON code_links(from_id);
CREATE INDEX IF NOT EXISTS idx_code_links_to ON code_links(to_id);
CREATE INDEX IF NOT EXISTS idx_code_links_kind ON code_links(kind);

CREATE TABLE IF NOT EXISTS unit_tables (
  unit_id TEXT NOT NULL,
  table_key TEXT NOT NULL,
  PRIMARY KEY (unit_id, table_key)
);

CREATE TABLE IF NOT EXISTS entries (
  id TEXT PRIMARY KEY,
  project_id TEXT NOT NULL,
  stack TEXT NOT NULL,
  kind TEXT NOT NULL,
  label TEXT NOT NULL,
  path TEXT,
  method TEXT,
  owner_unit_id TEXT,
  handler TEXT,
  raw_json TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_entries_owner ON entries(owner_unit_id);

CREATE TABLE IF NOT EXISTS raw_chains (
  id TEXT PRIMARY KEY,
  project_id TEXT NOT NULL,
  entry_id TEXT NOT NULL,
  raw_json TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS overrides (
  key TEXT PRIMARY KEY,
  unit_id TEXT NOT NULL,
  method TEXT,
  role_json TEXT NOT NULL,
  source TEXT NOT NULL,
  confidence REAL,
  reason TEXT,
  fingerprint TEXT,
  raw_json TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS chain_overrides (
  id TEXT PRIMARY KEY DEFAULT 'default',
  raw_json TEXT NOT NULL
);

-- L2: 功能链路层（以功能层方法为核心的原子能力抽象）
CREATE TABLE IF NOT EXISTS fchains (
  id TEXT PRIMARY KEY,
  project_id TEXT NOT NULL,
  stack TEXT NOT NULL,
  label TEXT NOT NULL,
  anchor_kind TEXT NOT NULL,
  anchor_unit TEXT NOT NULL,
  anchor_method TEXT,
  anchor_file TEXT NOT NULL,
  entry_count INTEGER NOT NULL DEFAULT 0,
  foundation_count INTEGER NOT NULL DEFAULT 0,
  table_count INTEGER NOT NULL DEFAULT 0,
  data_count INTEGER NOT NULL DEFAULT 0,
  support_count INTEGER NOT NULL DEFAULT 0,
  raw_json TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_fchains_proj ON fchains(project_id);
CREATE INDEX IF NOT EXISTS idx_fchains_anchor ON fchains(anchor_unit);

CREATE TABLE IF NOT EXISTS fchain_entries (
  fchain_id TEXT NOT NULL,
  entry_id TEXT NOT NULL,
  label TEXT NOT NULL,
  path TEXT,
  method TEXT,
  owner_unit TEXT,
  PRIMARY KEY (fchain_id, entry_id)
);

CREATE TABLE IF NOT EXISTS fchain_units (
  fchain_id TEXT NOT NULL,
  unit_id TEXT NOT NULL,
  role TEXT NOT NULL,
  label TEXT NOT NULL,
  file TEXT NOT NULL,
  PRIMARY KEY (fchain_id, unit_id, role)
);

CREATE INDEX IF NOT EXISTS idx_fchain_units_fc ON fchain_units(fchain_id);
CREATE INDEX IF NOT EXISTS idx_fchain_units_u ON fchain_units(unit_id);

CREATE TABLE IF NOT EXISTS fchain_tables (
  fchain_id TEXT NOT NULL,
  table_key TEXT NOT NULL,
  PRIMARY KEY (fchain_id, table_key)
);

CREATE TABLE IF NOT EXISTS fchain_links (
  from_fchain TEXT NOT NULL,
  to_fchain TEXT NOT NULL,
  kind TEXT NOT NULL,
  label TEXT,
  PRIMARY KEY (from_fchain, to_fchain, kind)
);

-- L3: 业务模块与协同层（跨工程）
CREATE TABLE IF NOT EXISTS modules (
  id TEXT PRIMARY KEY,
  name TEXT,
  summary TEXT,
  purpose TEXT,
  status TEXT NOT NULL DEFAULT 'confirmed',
  fchain_count INTEGER NOT NULL DEFAULT 0,
  project_count INTEGER NOT NULL DEFAULT 0,
  table_count INTEGER NOT NULL DEFAULT 0,
  raw_json TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS module_fchains (
  module_id TEXT NOT NULL,
  fchain_id TEXT NOT NULL,
  belong TEXT NOT NULL DEFAULT 'primary',
  PRIMARY KEY (module_id, fchain_id)
);

CREATE INDEX IF NOT EXISTS idx_module_fchains_m ON module_fchains(module_id);

CREATE TABLE IF NOT EXISTS module_links (
  from_module TEXT NOT NULL,
  to_module TEXT NOT NULL,
  kind TEXT NOT NULL DEFAULT 'dependsOn',
  PRIMARY KEY (from_module, to_module, kind)
);

CREATE TABLE IF NOT EXISTS module_tables (
  module_id TEXT NOT NULL,
  table_key TEXT NOT NULL,
  PRIMARY KEY (module_id, table_key)
);

CREATE TABLE IF NOT EXISTS annotations (
  id TEXT PRIMARY KEY,
  target_kind TEXT NOT NULL,
  target_id TEXT NOT NULL,
  goal TEXT,
  status TEXT,
  raw_json TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_annotations_target ON annotations(target_kind, target_id);

CREATE TABLE IF NOT EXISTS activity_logs (
  id TEXT PRIMARY KEY,
  timestamp TEXT NOT NULL,
  kind TEXT NOT NULL,
  raw_json TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS requirements (
  id TEXT PRIMARY KEY,
  status TEXT,
  module TEXT,
  raw_json TEXT NOT NULL
);
`;
