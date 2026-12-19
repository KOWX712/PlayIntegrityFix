import { io, isKsuWebui } from 'kernelsu-alt'
import type { File } from './file'
import { KsuIo } from './ksuIo'
import { MockFile } from './mockFile'
import { ShellFile } from './shellFile'

export const file: File =
  import.meta.env.DEV && !isKsuWebui()
    ? new MockFile()
    : io.support
      ? new KsuIo()
      : new ShellFile()
