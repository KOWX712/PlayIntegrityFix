import type { SVGProps } from 'react'

export interface IconProps extends SVGProps<SVGSVGElement> {
  slot?: string
}

// StatusCard
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=check&selected=Material+Symbols+Outlined:check_circle:FILL@1;wght@400;GRAD@0;opsz@24
export function CheckCircle(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M10.6,16.6l7.05-7.05l-1.4-1.4L10.6,13.8L7.75,10.95l-1.4,1.4L10.6,16.6ZM12,22q-2.07,0-3.9-0.79q-1.82-0.79-3.17-2.14Q3.58,17.73 2.79,15.9T2,12Q2,9.92 2.79,8.1Q3.58,6.27 4.93,4.93Q6.28,3.57 8.1,2.79Q9.93,2 12,2t3.9,0.79t3.17,2.14q1.35,1.35 2.14,3.17Q22,9.92 22,12t-0.79,3.9t-2.14,3.17q-1.35,1.35-3.17,2.14T12,22Z" />
    </svg>
  )
}
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=circle+up&selected=Material+Symbols+Outlined:arrow_circle_up:FILL@1;wght@400;GRAD@0;opsz@24
export function ArrowCircleUp(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M11,16h2V11.8l1.6,1.6L16,12L12,8L8,12l1.4,1.4L11,11.8V16Zm1,6q-2.07,0-3.9-0.79q-1.82-0.79-3.17-2.14Q3.58,17.73 2.79,15.9T2,12Q2,9.92 2.79,8.1Q3.58,6.27 4.93,4.93Q6.28,3.57 8.1,2.79Q9.93,2 12,2t3.9,0.79t3.17,2.14q1.35,1.35 2.14,3.17Q22,9.92 22,12t-0.79,3.9t-2.14,3.17q-1.35,1.35-3.17,2.14T12,22Z" />
    </svg>
  )
}
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=info&selected=Material+Symbols+Outlined:info:FILL@1;wght@400;GRAD@0;opsz@24
export function Info(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M11,17h2V11H11v6Zm1.71-8.29Q13,8.42 13,8q0-0.43-0.29-0.71T12,7T11.29,7.29T11,8q0,0.42 0.29,0.71T12,9t0.71-0.29ZM12,22q-2.07,0-3.9-0.79q-1.82-0.79-3.17-2.14Q3.58,17.73 2.79,15.9T2,12Q2,9.92 2.79,8.1Q3.58,6.27 4.93,4.93Q6.28,3.57 8.1,2.79Q9.93,2 12,2t3.9,0.79t3.17,2.14q1.35,1.35 2.14,3.17Q22,9.92 22,12t-0.79,3.9t-2.14,3.17q-1.35,1.35-3.17,2.14T12,22Z" />
    </svg>
  )
}
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=pause&selected=Material+Symbols+Outlined:pause_circle:FILL@1;wght@400;GRAD@0;opsz@24
export function PauseCircle(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M9,16h2V8H9v8Zm4,0h2V8H13v8Zm-1,6q-2.07,0-3.9-0.79q-1.82-0.79-3.17-2.14Q3.58,17.73 2.79,15.9T2,12Q2,9.92 2.79,8.1Q3.58,6.27 4.93,4.93Q6.28,3.57 8.1,2.79Q9.93,2 12,2t3.9,0.79t3.17,2.14q1.35,1.35 2.14,3.17Q22,9.92 22,12t-0.79,3.9t-2.14,3.17q-1.35,1.35-3.17,2.14T12,22Z" />
    </svg>
  )
}
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=error&selected=Material+Symbols+Outlined:error:FILL@1;wght@400;GRAD@0;opsz@24
export function Error(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M12.71,16.71Q13,16.43 13,16t-0.29-0.71T12,15t-0.71,0.29T11,16t0.29,0.71T12,17t0.71-0.29ZM11,13h2V7H11v6Zm1,9q-2.07,0-3.9-0.79q-1.82-0.79-3.17-2.14Q3.58,17.73 2.79,15.9T2,12Q2,9.92 2.79,8.1Q3.58,6.27 4.93,4.93Q6.28,3.57 8.1,2.79Q9.93,2 12,2t3.9,0.79t3.17,2.14q1.35,1.35 2.14,3.17Q22,9.92 22,12t-0.79,3.9t-2.14,3.17q-1.35,1.35-3.17,2.14T12,22Z" />
    </svg>
  )
}
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=warning&selected=Material+Symbols+Outlined:warning:FILL@1;wght@400;GRAD@0;opsz@24
export function Warning(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M1,21L12,2L23,21H1Zm11.71-3.29Q13,17.43 13,17t-0.29-0.71T12,16t-0.71,0.29T11,17t0.29,0.71T12,18t0.71-0.29ZM11,15h2V10H11v5Z" />
    </svg>
  )
}

// TopAppBar
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=arrow&selected=Material+Symbols+Outlined:arrow_back:FILL@0;wght@400;GRAD@0;opsz@24
export function ArrowBack(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M7.83,13l5.6,5.6L12,20L4,12l8-8l1.43,1.4L7.83,11H20v2H7.83Z" />
    </svg>
  )
}

// ImportExportMenu
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=more+v&selected=Material+Symbols+Outlined:more_vert:FILL@0;wght@400;GRAD@0;opsz@24
export function MoreVert(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M12,20q-0.82,0-1.41-0.59T10,18t0.59-1.41T12,16t1.41,0.59Q14,17.18 14,18t-0.59,1.41T12,20Zm0-6q-0.82,0-1.41-0.59T10,12t0.59-1.41T12,10t1.41,0.59Q14,11.18 14,12t-0.59,1.41T12,14Zm0-6q-0.82,0-1.41-0.59T10,6t0.59-1.41T12,4t1.41,0.59Q14,5.18 14,6T13.41,7.41T12,8Z" />
    </svg>
  )
}
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=check&selected=Material+Symbols+Outlined:check:FILL@0;wght@400;GRAD@0;opsz@24
export function Check(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M9.55,18l-5.7-5.7l1.43-1.42l4.28,4.28l9.18-9.18L20.15,7.4L9.55,18Z"/>
    </svg>
  )
}
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=download&selected=Material+Symbols+Outlined:download:FILL@0;wght@400;GRAD@0;opsz@24
export function Download(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M12,16L7,11L8.4,9.55l2.6,2.6V4h2v8.15l2.6-2.6L17,11l-5,5ZM6,20q-0.82,0-1.41-0.59T4,18V15H6v3H18V15h2v3q0,0.82-0.59,1.41T18,20H6Z" />
    </svg>
  )
}
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=upload&selected=Material+Symbols+Outlined:upload:FILL@0;wght@400;GRAD@0;opsz@24
export function Upload(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M11,16V7.85l-2.6,2.6L7,9l5-5l5,5l-1.4,1.45L13,7.85V16H11ZM6,20q-0.82,0-1.41-0.59T4,18V15H6v3H18V15h2v3q0,0.82-0.59,1.41T18,20H6Z" />
    </svg>
  )
}

// HomePage
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=rule&selected=Material+Symbols+Outlined:rule:FILL@0;wght@400;GRAD@0;opsz@24
export function Rule(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M14.4,20L13,18.6L15.6,16L13,13.4L14.4,12L17,14.6L19.6,12L21,13.4L18.4,16L21,18.6L19.6,20L17,17.4L14.4,20Zm1.97-9L12.83,7.45l1.4-1.4l2.13,2.12L20.6,3.92L22,5.35L16.38,11ZM2,17V15h9v2H2ZM2,9V7h9V9H2Z" />
    </svg>
  )
}
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=tune&selected=Material+Symbols+Outlined:tune:FILL@0;wght@400;GRAD@0;opsz@24
export function Tune(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M11,21V15h2v2h8v2H13v2H11ZM3,19V17H9v2H3Zm4-4V13H3V11H7V9H9v6H7Zm4-2V11H21v2H11Zm4-4V3h2V5h4V7H17V9H15ZM3,7V5H13V7H3Z" />
    </svg>
  )
}
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=block&selected=Material+Symbols+Outlined:block:FILL@0;wght@400;GRAD@0;opsz@24
export function Block(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M8.1,21.21q-1.82-0.79-3.17-2.14Q3.58,17.73 2.79,15.9T2,12Q2,9.92 2.79,8.1Q3.58,6.27 4.93,4.93Q6.28,3.57 8.1,2.79Q9.93,2 12,2t3.9,0.79t3.17,2.14q1.35,1.35 2.14,3.17Q22,9.92 22,12t-0.79,3.9t-2.14,3.17q-1.35,1.35-3.17,2.14T12,22q-2.07,0-3.9-0.79ZM12,20q1.35,0 2.6-0.44t2.3-1.26L5.7,7.1Q4.88,8.15 4.44,9.4T4,12q0,3.35 2.33,5.68T12,20Zm6.3-3.1q0.82-1.05 1.26-2.3T20,12q0-3.35-2.32-5.68T12,4Q10.65,4 9.4,4.44T7.1,5.7L18.3,16.9ZM12,12Z" />
    </svg>
  )
}
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=desc&selected=Material+Symbols+Outlined:description:FILL@0;wght@400;GRAD@0;opsz@24
export function Description(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M8,18h8V16H8v2Zm0-4h8V12H8v2ZM6,22q-0.82,0-1.41-0.59T4,20V4Q4,3.17 4.59,2.59T6,2h8l6,6V20q0,0.82-0.59,1.41T18,22H6ZM13,9V4H6V20H18V9H13ZM6,4V9V4V9V20V4Z" />
    </svg>
  )
}
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=history&selected=Material+Symbols+Outlined:history:FILL@0;wght@400;GRAD@0;opsz@24
export function History(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M12,21q-3.45,0-6.01-2.29Q3.43,16.43 3.05,13H5.1q0.35,2.6 2.31,4.3T12,19q2.93,0 4.96-2.04Q19,14.93 19,12q0-2.93-2.04-4.96T12,5Q10.28,5 8.78,5.8T6.25,8H9v2H3V4H5V6.35q1.28-1.6 3.11-2.47T12,3q1.88,0 3.51,0.71t2.85,1.93t1.93,2.85T21,12t-0.71,3.51t-1.93,2.85t-2.85,1.93T12,21Zm2.8-4.8L11,12.4V7h2v4.6l3.2,3.2l-1.4,1.4Z" />
    </svg>
  )
}
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=transl&selected=Material+Symbols+Outlined:translate:FILL@0;wght@400;GRAD@0;opsz@24
export function Translate(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M11.9,22l4.55-12h2.1L23.1,22H21l-1.07-3.05H15.08L14,22H11.9ZM4,19L2.6,17.6l5.05-5.05q-0.88-0.88-1.59-2T4.75,8h2.1q0.5,0.97 1,1.7t1.2,1.45q0.82-0.82 1.71-2.31T12.1,6H1V4H8V2h2V4h7V6H14.1q-0.53,1.8-1.58,3.7t-2.07,2.9l2.4,2.45L12.1,17.1L9.05,13.98L4,19Zm11.7-1.8h3.6l-1.8-5.1l-1.8,5.1Z" />
    </svg>
  )
}
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=play&selected=Material+Symbols+Outlined:play_arrow:FILL@1;wght@400;GRAD@0;opsz@24
export function PlayArrow(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M8,19V5l11,7L8,19Z" />
    </svg>
  )
}

// TerminalPage
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=down+arrow&selected=Material+Symbols+Outlined:arrow_downward:FILL@0;wght@400;GRAD@0;opsz@24
export function ArrowDownward(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M11,4V16.18l-5.6-5.6L4,12l8,8l8-8l-1.4-1.43L13,16.18V4H11Z" />
    </svg>
  )
}
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=clear&selected=Material+Symbols+Outlined:clear_all:FILL@0;wght@400;GRAD@0;opsz@24
export function ClearAll(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M3,17V15H17v2H3Zm2-4V11H19v2H5ZM7,9V7H21V9H7Z" />
    </svg>
  )
}

// CustomConfigurationPage
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=add&selected=Material+Symbols+Outlined:add:FILL@0;wght@400;GRAD@0;opsz@24
export function Add(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M11,13H5V11h6V5h2v6h6v2H13v6H11V13Z" />
    </svg>
  )
}
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=android&selected=Material+Symbols+Outlined:android:FILL@0;wght@400;GRAD@0;opsz@24
export function Android(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M1,18q0.25-2.63 1.6-4.78t3.48-3.5L4.15,6.5Q3.93,6.15 4.04,5.75T4.5,5.15Q4.85,4.93 5.25,5.02q0.4,0.1 0.6,0.45l2,3.33Q8.8,8.4 9.84,8.2T12,8t2.16,0.2t1.99,0.6l2-3.33q0.2-0.35 0.6-0.45q0.4-0.1 0.75,0.13q0.35,0.2 0.45,0.6T19.85,6.5L17.93,9.73q2.13,1.35 3.48,3.5T23,18H1Zm17.01-3.79q0.04-0.44-0.24-0.86T17.1,12.8t-0.73,0.1Q16.05,13.13 16,13.55q-0.05,0.43 0.23,0.85q0.27,0.43 0.69,0.56t0.74-0.09t0.36-0.66ZM7.1,14.95q0.4-0.13 0.67-0.55q0.28-0.42 0.24-0.86T7.65,12.88T6.91,12.79T6.23,13.35Q5.95,13.77 6,14.2t0.38,0.65t0.73,0.1Z" />
    </svg>
  )
}
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=refresh&selected=Material+Symbols+Outlined:refresh:FILL@0;wght@400;GRAD@0;opsz@24
export function Refresh(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M12,20q-3.35,0-5.68-2.32T4,12T6.33,6.32T12,4q1.73,0 3.3,0.71Q16.88,5.43 18,6.75V4h2v7H13V9h4.2q-0.8-1.4-2.19-2.2T12,6Q9.5,6 7.75,7.75T6,12t1.75,4.25T12,18q1.93,0 3.48-1.1T17.65,14h2.1q-0.7,2.65-2.85,4.32T12,20Z" />
    </svg>
  )
}

// General
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=chevron+right&selected=Material+Symbols+Outlined:chevron_right:FILL@0;wght@400;GRAD@0;opsz@24
export function ChevronRight(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M12.6,12L8,7.4L9.4,6l6,6l-6,6L8,16.6L12.6,12Z" />
    </svg>
  )
}
// https://fonts.google.com/icons?icon.color=%23e3e3e3&icon.query=delete&selected=Material+Symbols+Outlined:delete:FILL@0;wght@400;GRAD@0;opsz@24
export function Delete(props: IconProps) {
  return (
    <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M7,21q-0.82,0-1.41-0.59T5,19V6H4V4H9V3h6V4h5V6H19V19q0,0.82-0.59,1.41T17,21H7ZM17,6H7V19H17V6ZM9,17h2V8H9v9Zm4,0h2V8H13v9ZM7,6V19V6Z" />
    </svg>
  )
}
