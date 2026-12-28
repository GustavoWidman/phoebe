/**
 * The contract's messages as the app reads them. The server leaves out what it does not know;
 * parsing puts null in its place, so a field is always there and says so itself.
 */
import type * as wire from './types.ts';

type Plain = string | number | boolean | null | undefined;

type Read<T> = T extends Plain | wire.LogLine
	? T
	: {
			[K in keyof T]-?: undefined extends T[K] ? Read<Exclude<T[K], undefined>> | null : Read<T[K]>;
		};

export type {
	AlertId,
	AlertState,
	Hello,
	Hostname,
	Latency,
	Level,
	LogContext,
	LogEvent,
	LogLine,
	LogSource,
	LogVolume,
	MachineTrend,
	Ms,
	Node,
	NodeLatency,
	Os,
	ServiceId,
	ServiceName,
	ServiceTrend,
	Severity,
	SignedIn,
	TimelineEntry,
	Trends,
	UnitState,
	Viewer
} from './types.ts';

export type Alert = Read<wire.Alert>;
export type AlertDetail = Read<wire.AlertDetail>;
export type Change = Read<wire.Change>;
export type FailedUnit = Read<wire.FailedUnit>;
export type Hardware = wire.Hardware;
export type Heartbeat = Read<wire.Heartbeat>;
export type LogPage = Read<wire.LogPage>;
export type Machine = Read<wire.Machine>;
export type MachineState = Read<wire.MachineState>;
export type Probe = Read<wire.Probe>;
export type ProbeView = Read<wire.ProbeView>;
export type Pulse = Read<wire.Pulse>;
export type PushView = Read<wire.PushView>;
export type Service = Read<wire.Service>;
export type Snapshot = Read<wire.Snapshot>;
export type StreamEvent = Read<wire.StreamEvent>;
export type Timer = Read<wire.Timer>;
export type UnitStatus = Read<wire.UnitStatus>;
export type Units = Read<wire.Units>;
export type Vitals = Read<wire.Vitals>;
export type Volume = wire.Volume;
