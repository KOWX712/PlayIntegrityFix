import { exec } from 'kernelsu-alt'
import { File } from './file'

export class ShellFile extends File {
  async exist(path: string): Promise<boolean> {
    const { errno } = await exec(`[ -e "${path}" ]`)
    return errno === 0
  }

  async isDirectory(path: string): Promise<boolean> {
    const { errno } = await exec(`[ -d "${path}" ]`)
    return errno === 0
  }

  async read(path: string): Promise<string> {
    const result = await exec(`cat "${path}"`)
    if (result.errno !== 0) throw new Error(`File.read failed (${result.errno}): ${result.stderr}`)
    return result.stdout
  }

  async write(path: string, data: string): Promise<void> {
    const tmpPath = `${path}.${Date.now()}.${Math.random().toString(36).slice(2)}.tmp`
    const result = await exec(`cat << 'FileEOF' > "${tmpPath}" && mv -f "${tmpPath}" "${path}"
${data.trim()}
FileEOF`)
    if (result.errno !== 0) {
      await exec(`rm -f "${tmpPath}"`).catch(() => {})
      throw new Error(`File.write failed (${result.errno}): ${result.stderr}`)
    }
  }

  async move(src: string, dst: string): Promise<void> {
    const result = await exec(`mv -f "${src}" "${dst}"`)
    if (result.errno !== 0) throw new Error(`File.move failed (${result.errno}): ${result.stderr}`)
  }

  async copy(src: string, dst: string): Promise<void> {
    if (src === dst) return
    const result = await exec(`cp -rf "${src}" "${dst}"`)
    if (result.errno !== 0) throw new Error(`File.copy failed (${result.errno}): ${result.stderr}`)
  }

  async delete(path: string): Promise<void> {
    const result = await exec(`rm -rf "${path}"`)
    if (result.errno !== 0) throw new Error(`File.delete failed (${result.errno}): ${result.stderr}`)
  }

  async createFile(path: string): Promise<void> {
    const result = await exec(`touch "${path}"`)
    if (result.errno !== 0) throw new Error(`File.createFile failed (${result.errno}): ${result.stderr}`)
  }

  async createDirectory(dir: string): Promise<void> {
    const result = await exec(`mkdir -p "${dir}"`)
    if (result.errno !== 0) throw new Error(`File.createDirectory failed (${result.errno}): ${result.stderr}`)
  }

  async setExecutable(path: string, executable = true, ownerOnly = false): Promise<void> {
    const mode = `${ownerOnly ? 'u' : 'a'}${executable ? '+' : '-'}x`
    const result = await exec(`chmod ${mode} "${path}"`)
    if (result.errno !== 0) throw new Error(`File.setExecutable failed (${result.errno}): ${result.stderr}`)
  }
}
