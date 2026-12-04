import { readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import process from 'node:process'

const version = process.argv[2]

if (!version || !/^\d+\.\d+\.\d+(?:-[0-9A-Z.-]+)?$/i.test(version)) {
  console.error(`Invalid semver version: "${version ?? ''}"`)
  process.exit(1)
}

const root = process.cwd()

const tauriConfPath = resolve(root, 'src-tauri/tauri.conf.json')
const tauriConf = JSON.parse(readFileSync(tauriConfPath, 'utf8'))
tauriConf.version = version
writeFileSync(tauriConfPath, `${JSON.stringify(tauriConf, null, 2)}\n`, 'utf8')

const cargoTomlPath = resolve(root, 'src-tauri/Cargo.toml')
const cargoToml = readFileSync(cargoTomlPath, 'utf8')
const updatedCargo = cargoToml.replace(
  /(\[package\][\s\S]+?^version\s*=\s*)"[^"]*"/m,
  `$1"${version}"`,
)
if (updatedCargo === cargoToml) {
  console.error('Failed to update version in src-tauri/Cargo.toml')
  process.exit(1)
}
writeFileSync(cargoTomlPath, updatedCargo, 'utf8')
