import { useState } from 'react';
import { Clock3 } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Field, FieldLabel } from '@/components/ui/field';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { Select, SelectContent, SelectGroup, SelectItem, SelectLabel, SelectTrigger, SelectValue } from '@/components/ui/select';

const clockParts = [
  { label: '时', options: Array.from({ length: 24 }, (_, value) => String(value).padStart(2, '0')) },
  { label: '分', options: Array.from({ length: 60 }, (_, value) => String(value).padStart(2, '0')) },
  { label: '秒', options: Array.from({ length: 60 }, (_, value) => String(value).padStart(2, '0')) },
];

const commonTimeZones = ['Asia/Shanghai', 'Asia/Hong_Kong', 'Asia/Taipei', 'Asia/Tokyo', 'UTC'];
const knownTimeZones = typeof Intl.supportedValuesOf === 'function' ? Intl.supportedValuesOf('timeZone') : [];
const otherTimeZones = knownTimeZones.filter(zone => !commonTimeZones.includes(zone));

interface PickerProps {
  id: string;
  value: string;
  onChange: (value: string) => void;
  invalid?: boolean;
  describedBy?: string;
}

export function TimePicker({ id, value, onChange, invalid, describedBy }: PickerProps) {
  const [open, setOpen] = useState(false);
  const [hours, minutes, seconds = '00'] = value.split(':');
  const current = [hours, minutes, seconds];

  return <Popover open={open} onOpenChange={setOpen}>
    <PopoverTrigger asChild>
      <Button id={id} type="button" variant="outline"
        className="w-full justify-between border-input bg-transparent font-normal tabular-nums"
        aria-invalid={invalid} aria-describedby={describedBy}>
        {current.join(':')}<Clock3 aria-hidden="true" className="text-muted-foreground" />
      </Button>
    </PopoverTrigger>
    <PopoverContent align="start" className="w-64 space-y-3 p-3" aria-label="选择启动时间">
      <div className="grid grid-cols-3 gap-2">
        {clockParts.map(({ label, options }, index) => {
          const partId = id + '-' + index;
          return <Field key={label} className="min-w-0 gap-1">
            <FieldLabel htmlFor={partId}>{label}</FieldLabel>
            <Select value={current[index]} onValueChange={part => {
              onChange(current.map((old, partIndex) => partIndex === index ? part : old).join(':'));
            }}>
              <SelectTrigger id={partId} className="w-full px-2 tabular-nums"><SelectValue /></SelectTrigger>
              <SelectContent position="popper" align="start" className="max-h-52 min-w-0">
                {options.map(option => <SelectItem key={option} value={option}>{option}</SelectItem>)}
              </SelectContent>
            </Select>
          </Field>;
        })}
      </div>
      <div className="flex justify-end">
        <Button type="button" size="sm" onClick={() => setOpen(false)}>完成</Button>
      </div>
    </PopoverContent>
  </Popover>;
}

export function TimeZoneSelect({ id, value, onChange, invalid, describedBy }: PickerProps) {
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
