import { Select, SelectContent, SelectGroup, SelectItem, SelectLabel, SelectTrigger, SelectValue } from '@/components/ui/select';

const commonTimeZones = ['Asia/Shanghai', 'Asia/Hong_Kong', 'Asia/Taipei', 'Asia/Tokyo', 'UTC'];
const knownTimeZones = typeof Intl.supportedValuesOf === 'function' ? Intl.supportedValuesOf('timeZone') : [];
const otherTimeZones = knownTimeZones.filter(zone => !commonTimeZones.includes(zone));

interface TimeZoneSelectProps {
  id: string;
  value: string;
  onChange: (value: string) => void;
  invalid?: boolean;
  describedBy?: string;
}

export function TimeZoneSelect({ id, value, onChange, invalid, describedBy }: TimeZoneSelectProps) {
  const includeSavedZone = !knownTimeZones.includes(value) && !commonTimeZones.includes(value);
  return <Select value={value} onValueChange={onChange}>
    <SelectTrigger id={id} className="w-full min-w-0"
      aria-invalid={invalid} aria-describedby={describedBy}><SelectValue /></SelectTrigger>
    <SelectContent position="popper" align="start" className="max-h-72 max-w-[calc(100vw-2rem)]">
      <SelectGroup>
        <SelectLabel>常用时区</SelectLabel>
        {includeSavedZone && <SelectItem value={value}>{value}</SelectItem>}
        {commonTimeZones.map(zone => <SelectItem key={zone} value={zone}>{zone}</SelectItem>)}
      </SelectGroup>
      {otherTimeZones.length > 0 && <SelectGroup>
        <SelectLabel>其他时区</SelectLabel>
        {otherTimeZones.map(zone => <SelectItem key={zone} value={zone}>{zone}</SelectItem>)}
      </SelectGroup>}
    </SelectContent>
  </Select>;
}
