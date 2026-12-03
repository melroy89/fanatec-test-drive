// SPDX-License-Identifier: GPL-2.0
/* Only transport dispatch is executed. No HID device is registered or USB request sent. */
#include <linux/module.h>
#include <linux/hid.h>
#include <linux/usb.h>
#include "hid-ftec.h"
#include "ids.inc"
#include "family.inc"
static bool enable_highres_dynamic_effects;
#include "rounding.inc"
static int client_start(struct hid_device *hdev, unsigned int mode)
{
	return mode == HID_CONNECT_HIDRAW ? 1 : -EINVAL;
}
static int transport(struct hid_device *hdev)
{
#define hid_hw_start client_start
#include "transport.inc"
#undef hid_hw_start
	return 2;
}
/* Minimal data owned by the pinned gain helper, with a spy at the FF upload boundary. */
struct gain_state {
    struct { struct ff_effect effects[1]; u8 condition_gain[1]; } client;
};
#define ftec_drv_data gain_state
#include "gain.inc"
#undef ftec_drv_data
static struct ff_effect uploaded;
static int record_upload(struct input_dev *dev, struct ff_effect *e, struct ff_effect *old)
{
    uploaded = *e;
    return 0;
}
static struct hid_device non_usb;
static int check_gain(void)
{
    static struct gain_state state;
    static struct ff_device ff = {.upload=record_upload};
    static const int types[]={FF_SPRING,FF_DAMPER,FF_INERTIA,FF_FRICTION};
    static const int gains[]={0,50,50,100,0};
    struct ff_effect *raw=state.client.effects;
    int i,j,k;
    non_usb.driver_data=&state;
    for (i=0;i<ARRAY_SIZE(types);i++) {
        raw->type=types[i];
        for(k=0;k<2;k++){
            raw->u.condition[k].left_coeff=k?32767:-32768;
            raw->u.condition[k].right_coeff=k?-1093:3277;
            raw->u.condition[k].deadband=41+k;
            raw->u.condition[k].center=13+k;
            raw->u.condition[k].left_saturation=768;
            raw->u.condition[k].right_saturation=512;
        }
        for(j=0;j<ARRAY_SIZE(gains);j++){
            struct ff_effect expected=*raw;
            state.client.condition_gain[0]=gains[j];
            for(k=0;k<2;k++){
                expected.u.condition[k].left_coeff=(k?32767:-32768)*gains[j]/100;
                expected.u.condition[k].right_coeff=(k?-1093:3277)*gains[j]/100;
            }
            if(ftec_client_upload_effect(&non_usb,NULL,&ff,raw) ||
                memcmp(&expected.u.condition,&uploaded.u.condition,sizeof(expected.u.condition))) return -EINVAL;
        }
    }
    return 0;
}
static int __init test_decisions(void)
{
	static const struct { u16 pid; unsigned long flags; u8 type; } expected[] = {
		{0x038e,1,0},{0x0002,1,0},{0x0e04,0x91,0},
		{0x0e05,0x99,0},{0x0e06,0x99,0},{0x0e07,0x99,0},
		{8,0x81,FTEC_WHEELTYPE_CLUBSPORT_V25},{9,0x81,FTEC_WHEELTYPE_CLUBSPORT_V25},
		{10,0x81,FTEC_WHEELTYPE_CLUBSPORT_V25},{11,0x81,FTEC_WHEELTYPE_CLUBSPORT_V25},
		{12,0x81,FTEC_WHEELTYPE_CLUBSPORT_V25},{0x1839,2,0},{0x1a95,2,0}
	};
	int i, v, precision;
	if (transport(&non_usb) != -EINVAL) return -EINVAL;
	non_usb.group = HID_GROUP_STEAM;
	if (transport(&non_usb) != 1) return -EINVAL;
	for (i = 0; i < ARRAY_SIZE(expected); i++) {
		const struct hid_device_id *d = devices;
		for (; d->vendor; d++)
			if (d->product == expected[i].pid && d->bus == BUS_USB && d->vendor == 0x0eb7) break;
		if (!d->vendor || d->driver_data != expected[i].flags ||
		    ftec_wheel_type_from_pid(expected[i].pid) != expected[i].type) return -EINVAL;
	}
	for (precision = 0; precision < 2; precision++) {
		const int maximum = precision ? 255 : 15;
		enable_highres_dynamic_effects = precision;
		for (v = -32768; v <= 32767; v++) {
			int error = abs(ftecff_scale_resistance_coeff(v)*32767 - min(abs(v),32767)*maximum);
			if (error > 16383) return -ERANGE;
		}
	}
	if (check_gain()) return -EINVAL;
	pr_info("ftd-fixture: spring/resistance gain on both blocks, transport rejection, virtual client precedence, 13 device IDs and 131072 coefficient cases passed\n");
	return 0;
}
module_init(test_decisions);
MODULE_LICENSE("GPL");

MODULE_DESCRIPTION("Fanatec driver decision regression fixtures");
