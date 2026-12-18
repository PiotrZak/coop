/** Single architecture diagram — Auth → Registry → Route → backends. */

function Arrow({
  x1,
  y1,
  x2,
  y2,
}: {
  x1: number
  y1: number
  x2: number
  y2: number
}) {
  return <line x1={x1} y1={y1} x2={x2} y2={y2} markerEnd="url(#arch-arrow)" />
}

function Box({
  x,
  y,
  w,
  h,
  label,
  sub,
  accent,
}: {
  x: number
  y: number
  w: number
  h: number
  label: string
  sub?: string
  accent?: boolean
}) {
  return (
    <g>
      <rect
        x={x}
        y={y}
        width={w}
        height={h}
        rx={6}
        className={accent ? 'diagram-box accent' : 'diagram-box'}
      />
      <text
        x={x + w / 2}
        y={sub ? y + h / 2 - 6 : y + h / 2 + 4}
        className="diagram-label"
      >
        {label}
      </text>
      {sub ? (
        <text x={x + w / 2} y={y + h / 2 + 12} className="diagram-sub">
          {sub}
        </text>
      ) : null}
    </g>
  )
}

export function ArchitectureDiagram() {
  return (
    <svg
      className="diagram-svg"
      viewBox="0 0 720 220"
      role="img"
      aria-label="Caller authenticates at Coop, then routes to Lindle, MAS, or MCP"
    >
      <defs>
        <marker
          id="arch-arrow"
          viewBox="0 0 10 10"
          refX="9"
          refY="5"
          markerWidth="6"
          markerHeight="6"
          orient="auto-start-reverse"
        >
          <path d="M 0 0 L 10 5 L 0 10 z" className="diagram-arrowhead" />
        </marker>
      </defs>

      <Box x={16} y={80} w={110} h={60} label="Caller" sub="agent / service" />
      <Arrow x1={126} y1={110} x2={168} y2={110} />

      <rect x={176} y={36} width={300} height={148} rx={8} className="diagram-frame" />
      <text x={326} y={56} className="diagram-caption">
        Coop · AuthN → Registry → Route
      </text>
      <Box x={196} y={80} w={78} h={60} label="Auth" accent />
      <Arrow x1={274} y1={110} x2={298} y2={110} />
      <Box x={306} y={80} w={78} h={60} label="Registry" accent />
      <Arrow x1={384} y1={110} x2={408} y2={110} />
      <Box x={416} y={80} w={78} h={60} label="Route" accent />

      <Arrow x1={476} y1={100} x2={528} y2={58} />
      <Arrow x1={476} y1={110} x2={528} y2={110} />
      <Arrow x1={476} y1={120} x2={528} y2={162} />

      <Box x={536} y={36} w={160} h={44} label="agents_http" sub="Lindle / peers" />
      <Box x={536} y={88} w={160} h={44} label="mas" sub="MultiAgentSystem" />
      <Box x={536} y={140} w={160} h={44} label="mcp" sub="POST /agents/connect" />
    </svg>
  )
}
