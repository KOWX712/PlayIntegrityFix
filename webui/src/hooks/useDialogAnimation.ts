import type { MdDialog } from '@material/web/all'

const configuredDialogs = new WeakSet<MdDialog>()

/**
 * Customize MdDialog animation
 * @param dialog MdDialog instance
 */
export function setupDialogAnimation(dialog: MdDialog): void {
  if (configuredDialogs.has(dialog)) return
  configuredDialogs.add(dialog)

  const defaultOpenAnim = dialog.getOpenAnimation
  const defaultCloseAnim = dialog.getCloseAnimation
  const defaultClose = dialog.close
  let closingPromise: Promise<void> | null = null

  dialog.addEventListener('closed', () => {
    closingPromise = null
  })

  // MdDialog's animateDialog() aborts in-flight animations, causing an earlier
  // close() invocation to immediately close the native <dialog> without animating.
  dialog.close = (returnValue?: string) => {
    if (closingPromise) return closingPromise
    const promise = defaultClose.call(dialog, returnValue).finally(() => {
      if (closingPromise === promise) {
        closingPromise = null
      }
    })
    closingPromise = promise
    return promise
  }

  dialog.getOpenAnimation = () => {
    document.body.style.overflow = 'hidden'
    const defaultAnim = defaultOpenAnim.call(dialog)
    return {
      ...defaultAnim,
      dialog: [
        [
          [{ opacity: 0, transform: 'translateY(50px)' }, { opacity: 1, transform: 'translateY(0)' }],
          { duration: 300, easing: 'ease' },
        ],
      ],
      scrim: [
        [
          [{ opacity: 0 }, { opacity: 0.32 }],
          { duration: 300, easing: 'linear' },
        ],
      ],
      container: [],
    }
  }

  dialog.getCloseAnimation = () => {
    document.body.style.overflow = ''
    const defaultAnim = defaultCloseAnim.call(dialog)
    return {
      ...defaultAnim,
      dialog: [
        [
          [{ opacity: 1, transform: 'translateY(0)' }, { opacity: 0, transform: 'translateY(-50px)' }],
          { duration: 300, easing: 'ease' },
        ],
      ],
      scrim: [
        [
          [{ opacity: 0.32 }, { opacity: 0 }],
          { duration: 300, easing: 'linear' },
        ],
      ],
      container: [],
    }
  }
}
