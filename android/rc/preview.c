#include <jni.h>
#include <stdint.h>
#include <string.h>
extern int fm_inspect(const uint8_t*,size_t,const uint8_t*,size_t,uint8_t*);
JNIEXPORT jint JNICALL Java_tech_finux_qoinlocker_rc_Import_inspect(JNIEnv *e,jclass c,jbyteArray f,jbyteArray p,jbyteArray out){
    uint8_t file[4130],pass[4096],id[32];
    jsize n=(*e)->GetArrayLength(e,p);
    if(n>sizeof(pass)||(*e)->GetArrayLength(e,f)!=sizeof(file)||(*e)->GetArrayLength(e,out)!=32)return 1;
    (*e)->GetByteArrayRegion(e,f,0,sizeof(file),(jbyte*)file);
    (*e)->GetByteArrayRegion(e,p,0,n,(jbyte*)pass);
    int rc=fm_inspect(file,sizeof(file),pass,n,id);
    for(volatile uint8_t *v=pass;v<pass+sizeof(pass);++v)*v=0;
    if(!rc)(*e)->SetByteArrayRegion(e,out,0,32,(jbyte*)id);
    return rc;
}
