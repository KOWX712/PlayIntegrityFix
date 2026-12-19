import type { ReactNode } from 'react'

interface LayoutProps {
  header: ReactNode
  children: ReactNode
  noScroll?: boolean
}

export default function Layout({ header, children, noScroll = false }: LayoutProps) {
  return (
    <>
      <div className="pt-safe shrink-0" />
      {header}
      <section
        className={`w-full flex-1 min-h-0 ${noScroll ? 'flex flex-col overflow-hidden' : 'overflow-y-auto'}`}
      >
        <main
          className={`w-full max-w-200 mx-auto px-4 box-border flex flex-col gap-3 ${noScroll ? 'flex-1 min-h-0' : ''}`}
          style={{
            paddingBottom: noScroll
              ? 'calc(16px + var(--bottom-inset, 0px))'
              : 'calc(16px + var(--bottom-inset, 0px) + var(--fab-height, 0px))',
          }}
        >
          {children}
        </main>
      </section>
    </>
  )
}
